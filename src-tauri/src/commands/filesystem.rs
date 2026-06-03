use std::path::Path;
use walkdir::WalkDir;

const SUPPORTED_EXTENSIONS: &[&str] = &[
    // Standard formats
    "jpg", "jpeg", "png", "gif", "bmp", "tiff", "tif", "webp", "heic", "heif", "avif",
    // RAW formats
    "cr2", "cr3", "nef", "nrw", "arw", "srf", "sr2", "dng", "orf", "rw2", "pef", "raf", "3fr",
    "mos", "mrw", "x3f", "erf", "kdc", "dcr",
];

#[derive(serde::Serialize)]
pub struct ScanResult {
    pub files: Vec<String>,
    pub total_count: usize,
    pub skipped_count: usize,
}

#[tauri::command]
pub async fn scan_folder(path: String, recursive: bool) -> Result<ScanResult, String> {
    let root = Path::new(&path);
    if !root.exists() {
        return Err(format!("Directory does not exist: {}", path));
    }
    if !root.is_dir() {
        return Err(format!("Path is not a directory: {}", path));
    }

    let mut files = Vec::new();
    let mut skipped = 0;

    let walker = if recursive {
        WalkDir::new(&path).follow_links(true)
    } else {
        WalkDir::new(&path).max_depth(1).follow_links(true)
    };

    for entry in walker.into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_file() {
            if let Some(ext) = entry.path().extension() {
                let ext_lower = ext.to_string_lossy().to_lowercase();
                if SUPPORTED_EXTENSIONS.contains(&ext_lower.as_str()) {
                    files.push(entry.path().to_string_lossy().to_string());
                } else {
                    skipped += 1;
                }
            } else {
                skipped += 1;
            }
        }
    }

    // Sort by filename for consistent ordering
    files.sort();

    let total = files.len();
    Ok(ScanResult {
        files,
        total_count: total,
        skipped_count: skipped,
    })
}

#[tauri::command]
pub async fn get_supported_extensions() -> Vec<String> {
    SUPPORTED_EXTENSIONS.iter().map(|s| s.to_string()).collect()
}

/// List immediate subdirectories of a folder, along with photo count for each.
#[tauri::command]
pub async fn list_subdirectories(path: String) -> Result<Vec<SubdirInfo>, String> {
    let root = std::path::Path::new(&path);
    if !root.exists() || !root.is_dir() {
        return Err(format!("Not a valid directory: {}", path));
    }

    let entries = std::fs::read_dir(root)
        .map_err(|e| format!("Failed to read directory: {}", e))?;

    let mut dirs: Vec<SubdirInfo> = Vec::new();
    for entry in entries.filter_map(|e| e.ok()) {
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if !ft.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().to_string();
        // Skip hidden directories
        if dir_name.starts_with('.') {
            continue;
        }
        let dir_path = entry.path();

        // Count photos (non-recursive, immediate children only)
        let photo_count = std::fs::read_dir(&dir_path)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter(|e| {
                        e.file_type().map(|ft| ft.is_file()).unwrap_or(false)
                            && e.path()
                                .extension()
                                .map(|ext| {
                                    SUPPORTED_EXTENSIONS
                                        .contains(&ext.to_string_lossy().to_lowercase().as_str())
                                })
                                .unwrap_or(false)
                    })
                    .count()
            })
            .unwrap_or(0);

        // Check if it has subdirectories
        let has_children = std::fs::read_dir(&dir_path)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .any(|e| {
                        e.file_type().map(|ft| ft.is_dir()).unwrap_or(false)
                            && !e.file_name().to_string_lossy().starts_with('.')
                    })
            })
            .unwrap_or(false);

        dirs.push(SubdirInfo {
            name: dir_name,
            path: dir_path.to_string_lossy().to_string(),
            photo_count,
            has_children,
        });
    }

    dirs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(dirs)
}

#[derive(serde::Serialize)]
pub struct SubdirInfo {
    pub name: String,
    pub path: String,
    pub photo_count: usize,
    pub has_children: bool,
}

#[derive(serde::Serialize)]
pub struct QuickLocation {
    /// "drive" | "shell" | "onedrive"
    pub kind: String,
    pub name: String,
    pub path: String,
}

/// Enumerate "Quick Access" starting points for the folder picker:
/// local + logical drives, common shell folders (Pictures / Documents /
/// Desktop / Downloads / Home), and any OneDrive root(s) the user has
/// signed into. The frontend renders these as one-click shortcuts.
#[tauri::command]
pub async fn list_quick_locations() -> Result<Vec<QuickLocation>, String> {
    tokio::task::spawn_blocking(|| -> Vec<QuickLocation> {
        let mut out: Vec<QuickLocation> = Vec::new();

        // Shell folders — Home first, then media-relevant ones.
        let shell_specs: &[(&str, fn() -> Option<std::path::PathBuf>)] = &[
            ("Home", dirs::home_dir),
            ("Desktop", dirs::desktop_dir),
            ("Documents", dirs::document_dir),
            ("Pictures", dirs::picture_dir),
            ("Downloads", dirs::download_dir),
        ];
        for (label, getter) in shell_specs {
            if let Some(p) = getter() {
                if p.is_dir() {
                    out.push(QuickLocation {
                        kind: "shell".into(),
                        name: (*label).into(),
                        path: p.to_string_lossy().to_string(),
                    });
                }
            }
        }

        // OneDrive folders — collect from three sources and dedupe:
        //   1. Env vars: OneDrive, OneDriveConsumer, OneDriveCommercial
        //   2. Registry HKCU\Software\Microsoft\OneDrive\Accounts\*\UserFolder
        //      (this catches multiple business accounts that env vars miss)
        //   3. Filesystem scan of %USERPROFILE% for OneDrive* directories
        //
        // The display name is taken from the leaf folder name so the user
        // sees the same labels Explorer shows ("OneDrive - Personal",
        // "OneDrive - <Tenant Name>", etc.).
        let mut onedrive_paths: Vec<String> = Vec::new();
        let push_unique = |paths: &mut Vec<String>, p: &str| {
            let normalized = p.trim_end_matches(['/', '\\']).to_string();
            if normalized.is_empty() {
                return;
            }
            if !std::path::Path::new(&normalized).is_dir() {
                return;
            }
            let canon = normalized.to_lowercase();
            if !paths.iter().any(|x| x.to_lowercase() == canon) {
                paths.push(normalized);
            }
        };

        for var in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
            if let Ok(p) = std::env::var(var) {
                push_unique(&mut onedrive_paths, &p);
            }
        }

        // Registry: enumerate every account's UserFolder. `reg.exe` ships
        // with Windows so no extra deps; we parse the textual output.
        #[cfg(target_os = "windows")]
        {
            if let Ok(output) = crate::commands::process::no_window_command("reg")
                .args([
                    "query",
                    r"HKCU\Software\Microsoft\OneDrive\Accounts",
                    "/s",
                    "/v",
                    "UserFolder",
                ])
                .output()
            {
                if output.status.success() {
                    let text = String::from_utf8_lossy(&output.stdout);
                    for line in text.lines() {
                        let trimmed = line.trim();
                        // Lines look like:
                        //   UserFolder    REG_SZ    C:\Users\me\OneDrive
                        if let Some(idx) = trimmed.find("REG_SZ") {
                            let after = trimmed[idx + "REG_SZ".len()..].trim();
                            if !after.is_empty() {
                                push_unique(&mut onedrive_paths, after);
                            }
                        }
                    }
                }
            }
        }

        // Home-dir scan as final fallback / belt-and-suspenders for any
        // mounted OneDrive folder we missed.
        if let Some(home) = dirs::home_dir() {
            if let Ok(read) = std::fs::read_dir(&home) {
                for entry in read.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if !name.starts_with("OneDrive") {
                        continue;
                    }
                    let p = entry.path();
                    if !p.is_dir() {
                        continue;
                    }
                    push_unique(&mut onedrive_paths, &p.to_string_lossy());
                }
            }
        }

        for p in onedrive_paths {
            let leaf = std::path::Path::new(&p)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "OneDrive".into());
            out.push(QuickLocation {
                kind: "onedrive".into(),
                name: leaf,
                path: p,
            });
        }

        // Drives. On Windows, probe A:\ through Z:\ for existence. On
        // other platforms, surface the filesystem root.
        #[cfg(target_os = "windows")]
        {
            for letter in b'A'..=b'Z' {
                let path = format!("{}:\\", letter as char);
                if std::path::Path::new(&path).is_dir() {
                    out.push(QuickLocation {
                        kind: "drive".into(),
                        name: format!("{}:", letter as char),
                        path,
                    });
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            out.push(QuickLocation {
                kind: "drive".into(),
                name: "/".into(),
                path: "/".into(),
            });
        }

        out
    })
    .await
    .map_err(|e| format!("list_quick_locations join: {}", e))
}

/// Pick a folder using the modern Windows Explorer-style dialog (IFileOpenDialog).
/// Shows the full Explorer view with navigation pane, photo thumbnails, and preview.
#[tauri::command]
pub async fn pick_folder(
    title: String,
    default_path: Option<String>,
) -> Result<Option<String>, String> {
    #[cfg(target_os = "windows")]
    {
        let result = tokio::task::spawn_blocking(move || -> Result<Option<String>, String> {
            unsafe { windows_pick_folder_modern(&title, default_path.as_deref()) }
        })
        .await
        .map_err(|e| format!("Thread error: {}", e))?;

        result
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (title, default_path);
        Ok(None)
    }
}

/// Use IFileOpenDialog with FOS_PICKFOLDERS for a modern Explorer-style folder picker.
/// Shows tree navigation, photo thumbnails, preview pane, search, breadcrumb bar.
#[cfg(target_os = "windows")]
unsafe fn windows_pick_folder_modern(
    title: &str,
    default_path: Option<&str>,
) -> Result<Option<String>, String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::ptr;

    #[repr(C)]
    struct GUID {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    // CLSID_FileOpenDialog
    const CLSID_FILE_OPEN_DIALOG: GUID = GUID {
        data1: 0xDC1C5A9C, data2: 0xE88A, data3: 0x4dde,
        data4: [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7],
    };
    // IID_IFileOpenDialog
    const IID_IFILE_OPEN_DIALOG: GUID = GUID {
        data1: 0xd57c7288, data2: 0xd4ad, data3: 0x4768,
        data4: [0xbe, 0x02, 0x9d, 0x96, 0x95, 0x32, 0xd9, 0x60],
    };
    // IID_IShellItem
    const IID_ISHELL_ITEM: GUID = GUID {
        data1: 0x43826d1e, data2: 0xe718, data3: 0x42ee,
        data4: [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe],
    };

    const FOS_PICKFOLDERS: u32 = 0x00000020;
    const FOS_FORCEFILESYSTEM: u32 = 0x00000040;
    const SIGDN_FILESYSPATH: u32 = 0x80058000u32;

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv: *mut std::ffi::c_void, dw: u32) -> i32;
        fn CoUninitialize();
        fn CoCreateInstance(
            rclsid: *const GUID, outer: *mut std::ffi::c_void, ctx: u32,
            riid: *const GUID, ppv: *mut *mut std::ffi::c_void,
        ) -> i32;
        fn CoTaskMemFree(pv: *mut std::ffi::c_void);
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHCreateItemFromParsingName(
            path: *const u16, pbc: *mut std::ffi::c_void,
            riid: *const GUID, ppv: *mut *mut std::ffi::c_void,
        ) -> i32;
    }

    // IFileDialog vtable indices:
    //   0-2: IUnknown (QueryInterface, AddRef, Release)
    //   3: Show, 9: SetOptions, 10: GetOptions, 12: SetFolder, 17: SetTitle, 20: GetResult
    // IShellItem vtable:
    //   2: Release, 5: GetDisplayName

    CoInitializeEx(ptr::null_mut(), 0x2); // COINIT_APARTMENTTHREADED

    let mut dialog: *mut std::ffi::c_void = ptr::null_mut();
    let hr = CoCreateInstance(
        &CLSID_FILE_OPEN_DIALOG, ptr::null_mut(), 1,
        &IID_IFILE_OPEN_DIALOG, &mut dialog,
    );
    if hr < 0 || dialog.is_null() {
        CoUninitialize();
        return Err(format!("Failed to create IFileOpenDialog: 0x{:08X}", hr));
    }

    let vt = *(dialog as *const *const *const std::ffi::c_void);

    // GetOptions + SetOptions: add FOS_PICKFOLDERS
    let get_opts: unsafe extern "system" fn(*mut std::ffi::c_void, *mut u32) -> i32 =
        std::mem::transmute(*vt.add(10));
    let set_opts: unsafe extern "system" fn(*mut std::ffi::c_void, u32) -> i32 =
        std::mem::transmute(*vt.add(9));
    let mut opts: u32 = 0;
    get_opts(dialog, &mut opts);
    set_opts(dialog, opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM);

    // SetTitle
    let title_w: Vec<u16> = OsStr::new(title).encode_wide().chain(std::iter::once(0)).collect();
    let set_title: unsafe extern "system" fn(*mut std::ffi::c_void, *const u16) -> i32 =
        std::mem::transmute(*vt.add(17));
    set_title(dialog, title_w.as_ptr());

    // SetFolder to default path
    if let Some(dp) = default_path {
        if !dp.is_empty() && std::path::Path::new(dp).exists() {
            let pw: Vec<u16> = OsStr::new(dp).encode_wide().chain(std::iter::once(0)).collect();
            let mut si: *mut std::ffi::c_void = ptr::null_mut();
            if SHCreateItemFromParsingName(pw.as_ptr(), ptr::null_mut(), &IID_ISHELL_ITEM, &mut si) >= 0
                && !si.is_null()
            {
                let set_folder: unsafe extern "system" fn(*mut std::ffi::c_void, *mut std::ffi::c_void) -> i32 =
                    std::mem::transmute(*vt.add(12));
                set_folder(dialog, si);
                let si_vt = *(si as *const *const *const std::ffi::c_void);
                let rel: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32 =
                    std::mem::transmute(*si_vt.add(2));
                rel(si);
            }
        }
    }

    // Show dialog
    let show: unsafe extern "system" fn(*mut std::ffi::c_void, *mut std::ffi::c_void) -> i32 =
        std::mem::transmute(*vt.add(3));
    let hr_show = show(dialog, ptr::null_mut());

    let result = if hr_show < 0 {
        Ok(None) // User cancelled
    } else {
        let get_result: unsafe extern "system" fn(*mut std::ffi::c_void, *mut *mut std::ffi::c_void) -> i32 =
            std::mem::transmute(*vt.add(20));
        let mut ri: *mut std::ffi::c_void = ptr::null_mut();
        let hr_r = get_result(dialog, &mut ri);

        if hr_r >= 0 && !ri.is_null() {
            let ri_vt = *(ri as *const *const *const std::ffi::c_void);
            let get_name: unsafe extern "system" fn(*mut std::ffi::c_void, u32, *mut *mut u16) -> i32 =
                std::mem::transmute(*ri_vt.add(5));
            let mut name_ptr: *mut u16 = ptr::null_mut();
            let hr_n = get_name(ri, SIGDN_FILESYSPATH, &mut name_ptr);

            let path = if hr_n >= 0 && !name_ptr.is_null() {
                let len = (0..).take_while(|&i| *name_ptr.add(i) != 0).count();
                let s = std::slice::from_raw_parts(name_ptr, len);
                let p = std::ffi::OsString::from_wide(s);
                CoTaskMemFree(name_ptr as *mut std::ffi::c_void);
                Some(p.to_string_lossy().to_string())
            } else {
                None
            };

            let rel: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32 =
                std::mem::transmute(*ri_vt.add(2));
            rel(ri);
            Ok(path)
        } else {
            Ok(None)
        }
    };

    // Release dialog
    let rel: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32 =
        std::mem::transmute(*vt.add(2));
    rel(dialog);
    CoUninitialize();

    result
}
