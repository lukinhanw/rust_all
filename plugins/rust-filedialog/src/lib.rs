//! Per-user x64 COM InprocServer32 proxy for CLSID_FileOpenDialog and CLSID_FileSaveDialog.
//! Delegates to `rust-explorer.exe --pick` for standard file/folder dialogs while forwarding
//! unsupported or customized dialogs seamlessly to the real Windows `comdlg32.dll`.
#![allow(non_snake_case, unsafe_op_in_unsafe_fn)]

use std::{
    ffi::c_void,
    fs,
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    process::Command,
    ptr,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicIsize, AtomicU32, AtomicU64, Ordering::Relaxed},
    },
};
use windows::Win32::{
    Foundation::*,
    Storage::FileSystem::{FILE_ATTRIBUTE_NORMAL, WIN32_FIND_DATAW},
    System::{
        Com::{
            CoTaskMemAlloc, CoTaskMemFree, CreateBindCtx, IBindCtx,
            IClassFactory, IClassFactory_Impl,
        },
        LibraryLoader::{DisableThreadLibraryCalls, GetModuleFileNameW, GetProcAddress, LoadLibraryW},
        SystemInformation::GetSystemDirectoryW,
        Threading::INFINITE,
    },
    UI::{
        Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled},
        Shell::{
            Common::COMDLG_FILTERSPEC,
            PropertiesSystem::{IPropertyDescriptionList, IPropertyStore},
            *,
        },
        WindowsAndMessaging::{
            AllowSetForegroundWindow, DispatchMessageW, GA_ROOT, GetAncestor, MSG,
            MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT, SetForegroundWindow,
            TranslateMessage,
        },
    },
};
use windows_core::{BOOL, Error, GUID, HRESULT, IUnknown, Interface, PCWSTR, PWSTR, Ref, Result, implement};
use winrust_common::filedialog::{FilterSpec, PickKind, PickRequest, PickResponse};

static DLL_HMOD: AtomicIsize = AtomicIsize::new(0);
static OBJ_COUNT: AtomicU32 = AtomicU32::new(0);
static LOCK_COUNT: AtomicU32 = AtomicU32::new(0);
static REQ_SEQ: AtomicU64 = AtomicU64::new(1);
static COMDLG32: OnceLock<isize> = OnceLock::new();

const HR_CANCELLED: HRESULT = HRESULT(0x8007_04C7u32 as i32); // HRESULT_FROM_WIN32(ERROR_CANCELLED)
const HR_NOAGGREGATION: HRESULT = HRESULT(0x8004_0110u32 as i32); // CLASS_E_NOAGGREGATION
const HR_CLASSNOTAVAILABLE: HRESULT = HRESULT(0x8004_0111u32 as i32); // CLASS_E_CLASSNOTAVAILABLE

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(
    hinst: HMODULE,
    reason: u32,
    _reserved: *mut c_void,
) -> BOOL {
    if reason == 1 {
        // DLL_PROCESS_ATTACH
        DLL_HMOD.store(hinst.0 as isize, Relaxed);
        let _ = DisableThreadLibraryCalls(hinst);
    }
    BOOL(1)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllCanUnloadNow() -> HRESULT {
    if OBJ_COUNT.load(Relaxed) == 0 && LOCK_COUNT.load(Relaxed) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if rclsid.is_null() || riid.is_null() || ppv.is_null() {
        return E_INVALIDARG;
    }
    *ppv = ptr::null_mut();
    let clsid = *rclsid;
    let kind = if clsid == FileOpenDialog {
        PickKind::OpenFile
    } else if clsid == FileSaveDialog {
        PickKind::SaveFile
    } else {
        return HR_CLASSNOTAVAILABLE;
    };

    let factory: IClassFactory = DialogClassFactory::new(kind).into();
    factory.query(riid, ppv)
}

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

unsafe fn pcwstr_to_string(p: &PCWSTR) -> String {
    if p.0.is_null() {
        return String::new();
    }
    p.to_string().unwrap_or_default()
}

fn real_comdlg32_factory(clsid: &GUID) -> Result<IClassFactory> {
    let hmod_raw = *COMDLG32.get_or_init(|| unsafe {
        let mut sys = [0u16; 260];
        let n = GetSystemDirectoryW(Some(&mut sys)) as usize;
        if n == 0 || n >= sys.len() {
            return 0;
        }
        let sys_dir = String::from_utf16_lossy(&sys[..n]);
        let dll = wide_z(&format!(r"{sys_dir}\comdlg32.dll"));
        match LoadLibraryW(PCWSTR(dll.as_ptr())) {
            Ok(h) => h.0 as isize,
            Err(_) => 0,
        }
    });
    if hmod_raw == 0 {
        return Err(Error::from_hresult(E_FAIL));
    }
    let hmod = HMODULE(hmod_raw as *mut c_void);
    type DllGetClassObjectFn =
        unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
    let proc = unsafe { GetProcAddress(hmod, windows_core::s!("DllGetClassObject")) }
        .ok_or_else(|| Error::from_hresult(E_FAIL))?;
    let get_obj: DllGetClassObjectFn = unsafe { std::mem::transmute(proc) };
    let mut raw: *mut c_void = ptr::null_mut();
    let hr = unsafe { get_obj(clsid, &IClassFactory::IID, &mut raw) };
    if hr.is_err() || raw.is_null() {
        return Err(Error::from_hresult(hr));
    }
    Ok(unsafe { IClassFactory::from_raw(raw) })
}

fn dll_dir() -> Option<PathBuf> {
    let raw = DLL_HMOD.load(Relaxed);
    if raw == 0 {
        return None;
    }
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(Some(HMODULE(raw as *mut c_void)), &mut buf) } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    PathBuf::from(String::from_utf16_lossy(&buf[..n])).parent().map(Path::to_path_buf)
}

fn rust_explorer_exe() -> Option<PathBuf> {
    if let Some(local) = dll_dir().map(|d| d.join("rust-explorer.exe")).filter(|p| p.is_file()) {
        return Some(local);
    }
    winrust_common::file_manager()
}

fn mru_key_name(guid: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        guid.data1,
        guid.data2,
        guid.data3,
        guid.data4[0],
        guid.data4[1],
        guid.data4[2],
        guid.data4[3],
        guid.data4[4],
        guid.data4[5],
        guid.data4[6],
        guid.data4[7],
    )
}

fn mru_file(guid: &GUID) -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("WinRust")
            .join("filedialog-mru")
            .join(format!("{}.txt", mru_key_name(guid))),
    )
}

fn load_mru_dir(guid: Option<&GUID>) -> Option<String> {
    let f = mru_file(guid?)?;
    let dir = fs::read_to_string(f).ok()?.trim().to_string();
    (!dir.is_empty() && Path::new(&dir).is_dir()).then_some(dir)
}

fn save_mru_dir(guid: Option<&GUID>, picked_path: &str, is_folder: bool) {
    let Some(f) = guid.and_then(mru_file) else {
        return;
    };
    let dir = if is_folder {
        PathBuf::from(picked_path)
    } else {
        match Path::new(picked_path).parent() {
            Some(p) => p.to_path_buf(),
            None => return,
        }
    };
    if dir.is_dir() {
        if let Some(parent) = f.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(f, dir.to_string_lossy().as_ref());
    }
}

fn shell_item_path(psi: &Ref<IShellItem>) -> Option<String> {
    let item = psi.as_ref()?;
    unsafe {
        let pw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = pw.to_string().ok();
        CoTaskMemFree(Some(pw.0 as *const c_void));
        s.filter(|p| !p.is_empty())
    }
}

#[implement(IFileSystemBindData)]
struct FileSystemBindData(Mutex<WIN32_FIND_DATAW>);

impl IFileSystemBindData_Impl for FileSystemBindData_Impl {
    fn SetFindData(&self, pfd: *const WIN32_FIND_DATAW) -> Result<()> {
        if pfd.is_null() {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        if let Ok(mut guard) = self.0.lock() {
            *guard = unsafe { *pfd };
            Ok(())
        } else {
            Err(Error::from_hresult(E_FAIL))
        }
    }

    fn GetFindData(&self, pfd: *mut WIN32_FIND_DATAW) -> Result<()> {
        if pfd.is_null() {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        if let Ok(guard) = self.0.lock() {
            unsafe { *pfd = *guard };
            Ok(())
        } else {
            Err(Error::from_hresult(E_FAIL))
        }
    }
}

fn path_to_shell_item(path: &str) -> Result<IShellItem> {
    let w = wide_z(path);
    if let Ok(item) = unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(w.as_ptr()), None) } {
        return Ok(item);
    }
    // For Save As targets that do not exist yet, supply a simple IFileSystemBindData bind context.
    let bind: IBindCtx = unsafe { CreateBindCtx(0) }?;
    let mut fd: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
    fd.dwFileAttributes = FILE_ATTRIBUTE_NORMAL.0;
    let fs_data: IFileSystemBindData = FileSystemBindData(Mutex::new(fd)).into();
    let unk: IUnknown = fs_data.cast()?;
    unsafe { bind.RegisterObjectParam(windows_core::w!("File System Bind Data"), &unk) }?;
    unsafe { SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), &bind) }
}

fn paths_to_shell_item_array(paths: &[String]) -> Result<IShellItemArray> {
    let mut pidls: Vec<*mut Common::ITEMIDLIST> = Vec::with_capacity(paths.len());
    for p in paths {
        let item = path_to_shell_item(p)?;
        let pidl = unsafe { SHGetIDListFromObject(&item) };
        match pidl {
            Ok(id) if !id.is_null() => pidls.push(id),
            _ => {
                for id in pidls {
                    unsafe { CoTaskMemFree(Some(id as *const c_void)) };
                }
                return Err(Error::from_hresult(E_FAIL));
            }
        }
    }
    let const_pidls: Vec<*const Common::ITEMIDLIST> = pidls.iter().map(|&p| p as *const _).collect();
    let res = unsafe { SHCreateShellItemArrayFromIDLists(&const_pidls) };
    for id in pidls {
        unsafe { CoTaskMemFree(Some(id as *const c_void)) };
    }
    res
}

fn alloc_cotask_wstr(s: &str) -> Result<PWSTR> {
    let w = wide_z(s);
    let bytes = w.len() * size_of::<u16>();
    let mem = unsafe { CoTaskMemAlloc(bytes) } as *mut u16;
    if mem.is_null() {
        return Err(Error::from_hresult(E_OUTOFMEMORY));
    }
    unsafe { ptr::copy_nonoverlapping(w.as_ptr(), mem, w.len()) };
    Ok(PWSTR(mem))
}

#[implement(IClassFactory)]
struct DialogClassFactory {
    kind: PickKind,
}

impl DialogClassFactory {
    fn new(kind: PickKind) -> Self {
        OBJ_COUNT.fetch_add(1, Relaxed);
        Self { kind }
    }
}

impl Drop for DialogClassFactory {
    fn drop(&mut self) {
        OBJ_COUNT.fetch_sub(1, Relaxed);
    }
}

impl IClassFactory_Impl for DialogClassFactory_Impl {
    fn CreateInstance(
        &self,
        punkouter: Ref<IUnknown>,
        riid: *const GUID,
        ppvobject: *mut *mut c_void,
    ) -> Result<()> {
        if ppvobject.is_null() || riid.is_null() {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        unsafe { *ppvobject = ptr::null_mut() };
        if !punkouter.is_null() {
            return Err(Error::from_hresult(HR_NOAGGREGATION));
        }
        let clsid = match self.kind {
            PickKind::SaveFile => FileSaveDialog,
            _ => FileOpenDialog,
        };
        let real_factory = real_comdlg32_factory(&clsid)?;
        if winrust_common::filedialog::disabled() || rust_explorer_exe().is_none() {
            let unk: IUnknown = unsafe { real_factory.CreateInstance(None) }?;
            let hr = unsafe { unk.query(riid, ppvobject) };
            return if hr.is_err() { Err(Error::from_hresult(hr)) } else { Ok(()) };
        }
        match self.kind {
            PickKind::SaveFile => {
                let inner: IFileSaveDialog = unsafe { real_factory.CreateInstance(None) }?;
                let base: IFileDialog = inner.cast()?;
                let proxy: IFileSaveDialog = SaveProxy::new(base, inner).into();
                let hr = unsafe { proxy.query(riid, ppvobject) };
                if hr.is_err() { Err(Error::from_hresult(hr)) } else { Ok(()) }
            }
            _ => {
                let inner: IFileOpenDialog = unsafe { real_factory.CreateInstance(None) }?;
                let base: IFileDialog = inner.cast()?;
                let proxy: IFileOpenDialog = OpenProxy::new(base, inner).into();
                let hr = unsafe { proxy.query(riid, ppvobject) };
                if hr.is_err() { Err(Error::from_hresult(hr)) } else { Ok(()) }
            }
        }
    }

    fn LockServer(&self, flock: BOOL) -> Result<()> {
        if flock.as_bool() {
            LOCK_COUNT.fetch_add(1, Relaxed);
        } else {
            let _ = LOCK_COUNT.try_update(Relaxed, Relaxed, |v| Some(v.saturating_sub(1)));
        }
        Ok(())
    }
}

struct DialogInner {
    is_save: bool,
    fallback: bool,
    used_custom: bool,
    options: u32,
    title: String,
    ok_label: String,
    cancel_label: String,
    file_name_label: String,
    folder: String,
    default_folder: String,
    client_guid: Option<GUID>,
    initial_name: String,
    default_ext: String,
    filter_index: u32,
    filters: Vec<FilterSpec>,
    picked_paths: Vec<String>,
    picked_filter_index: u32,
}

impl DialogInner {
    fn new(is_save: bool) -> Self {
        let mut options = (FOS_PATHMUSTEXIST.0 | FOS_NOCHANGEDIR.0) as u32;
        if is_save {
            options |= FOS_OVERWRITEPROMPT.0 as u32;
        } else {
            options |= FOS_FILEMUSTEXIST.0 as u32;
        }
        Self {
            is_save,
            fallback: false,
            used_custom: false,
            options,
            title: String::new(),
            ok_label: String::new(),
            cancel_label: String::new(),
            file_name_label: String::new(),
            folder: String::new(),
            default_folder: String::new(),
            client_guid: None,
            initial_name: String::new(),
            default_ext: String::new(),
            filter_index: 1,
            filters: Vec::new(),
            picked_paths: Vec::new(),
            picked_filter_index: 1,
        }
    }
}

struct DialogState {
    base: IFileDialog,
    inner: Mutex<DialogInner>,
}

impl DialogState {
    fn new(base: IFileDialog, is_save: bool) -> Self {
        Self {
            base,
            inner: Mutex::new(DialogInner::new(is_save)),
        }
    }

    fn customize(&self) -> Result<IFileDialogCustomize> {
        self.base.cast()
    }

    fn dialog2(&self) -> Result<IFileDialog2> {
        self.base.cast()
    }

    fn mark_fallback(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.fallback = true;
        }
    }

    fn show(&self, hwndowner: HWND) -> Result<()> {
        let req_opt: Option<(PickRequest, Option<GUID>, bool)> = (|| {
            let g = self.inner.lock().ok()?;
            if winrust_common::filedialog::disabled() || g.fallback {
                return None;
            }
            let all_non_storage = (g.options & FOS_ALLNONSTORAGEITEMS.0 as u32) != 0;
            let force_fs = (g.options & FOS_FORCEFILESYSTEM.0 as u32) != 0;
            if all_non_storage && !force_fs {
                return None;
            }
            let kind = if g.is_save {
                PickKind::SaveFile
            } else if (g.options & FOS_PICKFOLDERS.0 as u32) != 0 {
                PickKind::OpenFolder
            } else {
                PickKind::OpenFile
            };
            let initial_dir = if !g.folder.is_empty() {
                g.folder.clone()
            } else if let Some(mru) = load_mru_dir(g.client_guid.as_ref()) {
                mru
            } else {
                g.default_folder.clone()
            };
            let req = PickRequest {
                kind,
                multi: !g.is_save && (g.options & FOS_ALLOWMULTISELECT.0 as u32) != 0,
                file_must_exist: (g.options & FOS_FILEMUSTEXIST.0 as u32) != 0,
                path_must_exist: (g.options & FOS_PATHMUSTEXIST.0 as u32) != 0,
                overwrite_prompt: g.is_save && (g.options & FOS_OVERWRITEPROMPT.0 as u32) != 0,
                show_hidden: (g.options & FOS_FORCESHOWHIDDEN.0 as u32) != 0,
                owner_hwnd: hwndowner.0 as isize,
                title: g.title.clone(),
                ok_label: g.ok_label.clone(),
                cancel_label: g.cancel_label.clone(),
                file_name_label: g.file_name_label.clone(),
                initial_dir,
                initial_name: g.initial_name.clone(),
                default_ext: g.default_ext.clone(),
                filter_index: g.filter_index.max(1),
                filters: g.filters.clone(),
            };
            Some((req, g.client_guid, kind == PickKind::OpenFolder))
        })();

        let owner_opt = (!hwndowner.0.is_null()).then_some(hwndowner);
        let Some((req, client_guid, is_folder)) = req_opt else {
            return unsafe { self.base.Show(owner_opt) };
        };
        let Some(exe) = rust_explorer_exe() else {
            return unsafe { self.base.Show(owner_opt) };
        };

        let seq = REQ_SEQ.fetch_add(1, Relaxed);
        let pid = std::process::id();
        let tmp = std::env::temp_dir();
        let req_path = tmp.join(format!("rx-pick-{pid}-{seq}.req"));
        let res_path = tmp.join(format!("rx-pick-{pid}-{seq}.res"));
        if fs::write(&req_path, req.encode()).is_err() {
            return unsafe { self.base.Show(owner_opt) };
        }

        let mut child = match Command::new(exe)
            .arg("--pick")
            .arg(&req_path)
            .arg(&res_path)
            .env("RX_NO_HOOK", "1")
            .spawn()
        {
            Ok(c) => c,
            Err(_) => {
                let _ = fs::remove_file(&req_path);
                return unsafe { self.base.Show(owner_opt) };
            }
        };

        struct OwnerGuard {
            owner: HWND,
            was_enabled: bool,
        }
        impl Drop for OwnerGuard {
            fn drop(&mut self) {
                if !self.owner.0.is_null() && self.was_enabled {
                    unsafe {
                        let _ = EnableWindow(self.owner, true);
                        let _ = SetForegroundWindow(self.owner);
                    }
                }
            }
        }

        let root_owner = if !hwndowner.0.is_null() {
            let anc = unsafe { GetAncestor(hwndowner, GA_ROOT) };
            if !anc.0.is_null() { anc } else { hwndowner }
        } else {
            HWND::default()
        };
        let was_enabled = !root_owner.0.is_null() && unsafe { IsWindowEnabled(root_owner) }.as_bool();
        if was_enabled {
            unsafe {
                let _ = EnableWindow(root_owner, false);
            }
        }
        let _owner_guard = OwnerGuard {
            owner: root_owner,
            was_enabled,
        };
        let _ = unsafe { AllowSetForegroundWindow(child.id()) };

        let proc_handle = HANDLE(child.as_raw_handle());
        loop {
            if let Ok(Some(_)) = child.try_wait() {
                break;
            }
            let wait = unsafe { MsgWaitForMultipleObjects(Some(&[proc_handle]), false, INFINITE, QS_ALLINPUT) };
            if wait == WAIT_OBJECT_0 {
                break;
            }
            let mut msg = MSG::default();
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        let _ = child.wait();
        drop(_owner_guard);

        let resp_text = fs::read_to_string(&res_path).ok();
        let _ = fs::remove_file(&req_path);
        let _ = fs::remove_file(&res_path);

        let Some(resp) = resp_text.as_deref().and_then(PickResponse::decode) else {
            return unsafe { self.base.Show(owner_opt) };
        };
        if !resp.accepted || resp.paths.is_empty() {
            return Err(Error::from_hresult(HR_CANCELLED));
        }

        if let Ok(mut g) = self.inner.lock() {
            g.picked_paths = resp.paths.clone();
            g.picked_filter_index = resp.filter_index.max(1);
            g.used_custom = true;
        }
        save_mru_dir(client_guid.as_ref(), &resp.paths[0], is_folder);
        Ok(())
    }
}

macro_rules! impl_file_dialog_common {
    ($ty:ty) => {
        impl IModalWindow_Impl for $ty {
            fn Show(&self, hwndowner: HWND) -> Result<()> {
                self.state.show(hwndowner)
            }
        }

        impl IFileDialog_Impl for $ty {
            fn SetFileTypes(&self, cfiletypes: u32, rgfilterspec: *const COMDLG_FILTERSPEC) -> Result<()> {
                if cfiletypes > 0 && !rgfilterspec.is_null() {
                    let slice = unsafe { std::slice::from_raw_parts(rgfilterspec, cfiletypes as usize) };
                    let mut v = Vec::with_capacity(slice.len());
                    for f in slice {
                        v.push(FilterSpec {
                            name: unsafe { pcwstr_to_string(&f.pszName) },
                            spec: unsafe { pcwstr_to_string(&f.pszSpec) },
                        });
                    }
                    if let Ok(mut g) = self.state.inner.lock() {
                        g.filters = v;
                    }
                }
                if cfiletypes > 0 && !rgfilterspec.is_null() {
                    let slice = unsafe { std::slice::from_raw_parts(rgfilterspec, cfiletypes as usize) };
                    unsafe { self.state.base.SetFileTypes(slice) }
                } else {
                    unsafe { self.state.base.SetFileTypes(&[]) }
                }
            }

            fn SetFileTypeIndex(&self, ifiletype: u32) -> Result<()> {
                if let Ok(mut g) = self.state.inner.lock() {
                    g.filter_index = ifiletype.max(1);
                }
                unsafe { self.state.base.SetFileTypeIndex(ifiletype) }
            }

            fn GetFileTypeIndex(&self) -> Result<u32> {
                if let Ok(g) = self.state.inner.lock() {
                    if g.used_custom {
                        return Ok(g.picked_filter_index.max(1));
                    }
                }
                unsafe { self.state.base.GetFileTypeIndex() }
            }

            fn Advise(&self, pfde: Ref<IFileDialogEvents>) -> Result<u32> {
                unsafe { self.state.base.Advise(pfde.as_ref()) }
            }

            fn Unadvise(&self, dwcookie: u32) -> Result<()> {
                unsafe { self.state.base.Unadvise(dwcookie) }
            }

            fn SetOptions(&self, fos: FILEOPENDIALOGOPTIONS) -> Result<()> {
                if let Ok(mut g) = self.state.inner.lock() {
                    g.options = fos.0 as u32;
                }
                unsafe { self.state.base.SetOptions(fos) }
            }

            fn GetOptions(&self) -> Result<FILEOPENDIALOGOPTIONS> {
                unsafe { self.state.base.GetOptions() }
            }

            fn SetDefaultFolder(&self, psi: Ref<IShellItem>) -> Result<()> {
                if let Some(p) = shell_item_path(&psi) {
                    if let Ok(mut g) = self.state.inner.lock() {
                        g.default_folder = p;
                    }
                }
                unsafe { self.state.base.SetDefaultFolder(psi.as_ref()) }
            }

            fn SetFolder(&self, psi: Ref<IShellItem>) -> Result<()> {
                if let Some(p) = shell_item_path(&psi) {
                    if let Ok(mut g) = self.state.inner.lock() {
                        g.folder = p;
                    }
                }
                unsafe { self.state.base.SetFolder(psi.as_ref()) }
            }

            fn GetFolder(&self) -> Result<IShellItem> {
                if let Ok(g) = self.state.inner.lock() {
                    if g.used_custom {
                        if let Some(first) = g.picked_paths.first() {
                            let target = if !g.is_save && (g.options & FOS_PICKFOLDERS.0 as u32) != 0 {
                                first.clone()
                            } else {
                                Path::new(first)
                                    .parent()
                                    .map_or_else(|| first.clone(), |p| p.to_string_lossy().into_owned())
                            };
                            return path_to_shell_item(&target);
                        }
                    }
                }
                unsafe { self.state.base.GetFolder() }
            }

            fn GetCurrentSelection(&self) -> Result<IShellItem> {
                if let Ok(g) = self.state.inner.lock() {
                    if g.used_custom {
                        if let Some(first) = g.picked_paths.first() {
                            return path_to_shell_item(first);
                        }
                    }
                }
                unsafe { self.state.base.GetCurrentSelection() }
            }

            fn SetFileName(&self, pszname: &PCWSTR) -> Result<()> {
                let s = unsafe { pcwstr_to_string(pszname) };
                if let Ok(mut g) = self.state.inner.lock() {
                    g.initial_name = s;
                }
                unsafe { self.state.base.SetFileName(*pszname) }
            }

            fn GetFileName(&self) -> Result<PWSTR> {
                if let Ok(g) = self.state.inner.lock() {
                    if g.used_custom {
                        if let Some(first) = g.picked_paths.first() {
                            let leaf = Path::new(first)
                                .file_name()
                                .map_or_else(|| first.as_str(), |n| n.to_str().unwrap_or(first.as_str()));
                            return alloc_cotask_wstr(leaf);
                        }
                    }
                }
                unsafe { self.state.base.GetFileName() }
            }

            fn SetTitle(&self, psztitle: &PCWSTR) -> Result<()> {
                let s = unsafe { pcwstr_to_string(psztitle) };
                if let Ok(mut g) = self.state.inner.lock() {
                    g.title = s;
                }
                unsafe { self.state.base.SetTitle(*psztitle) }
            }

            fn SetOkButtonLabel(&self, psztext: &PCWSTR) -> Result<()> {
                let s = unsafe { pcwstr_to_string(psztext) };
                if let Ok(mut g) = self.state.inner.lock() {
                    g.ok_label = s;
                }
                unsafe { self.state.base.SetOkButtonLabel(*psztext) }
            }

            fn SetFileNameLabel(&self, pszlabel: &PCWSTR) -> Result<()> {
                let s = unsafe { pcwstr_to_string(pszlabel) };
                if let Ok(mut g) = self.state.inner.lock() {
                    g.file_name_label = s;
                }
                unsafe { self.state.base.SetFileNameLabel(*pszlabel) }
            }

            fn GetResult(&self) -> Result<IShellItem> {
                if let Ok(g) = self.state.inner.lock() {
                    if g.used_custom {
                        if let Some(first) = g.picked_paths.first() {
                            return path_to_shell_item(first);
                        }
                    }
                }
                unsafe { self.state.base.GetResult() }
            }

            fn AddPlace(&self, psi: Ref<IShellItem>, fdap: FDAP) -> Result<()> {
                unsafe { self.state.base.AddPlace(psi.as_ref(), fdap) }
            }

            fn SetDefaultExtension(&self, pszdefaultextension: &PCWSTR) -> Result<()> {
                let s = unsafe { pcwstr_to_string(pszdefaultextension) };
                if let Ok(mut g) = self.state.inner.lock() {
                    g.default_ext = s;
                }
                unsafe { self.state.base.SetDefaultExtension(*pszdefaultextension) }
            }

            fn Close(&self, hr: HRESULT) -> Result<()> {
                unsafe { self.state.base.Close(hr) }
            }

            fn SetClientGuid(&self, guid: *const GUID) -> Result<()> {
                if !guid.is_null() {
                    if let Ok(mut g) = self.state.inner.lock() {
                        g.client_guid = Some(unsafe { *guid });
                    }
                }
                unsafe { self.state.base.SetClientGuid(guid) }
            }

            fn ClearClientData(&self) -> Result<()> {
                if let Ok(g) = self.state.inner.lock() {
                    if let Some(f) = g.client_guid.as_ref().and_then(mru_file) {
                        let _ = fs::remove_file(f);
                    }
                }
                unsafe { self.state.base.ClearClientData() }
            }

            fn SetFilter(&self, pfilter: Ref<IShellItemFilter>) -> Result<()> {
                self.state.mark_fallback();
                unsafe { self.state.base.SetFilter(pfilter.as_ref()) }
            }
        }

        impl IFileDialog2_Impl for $ty {
            fn SetCancelButtonLabel(&self, pszlabel: &PCWSTR) -> Result<()> {
                let s = unsafe { pcwstr_to_string(pszlabel) };
                if let Ok(mut g) = self.state.inner.lock() {
                    g.cancel_label = s;
                }
                unsafe { self.state.dialog2()?.SetCancelButtonLabel(*pszlabel) }
            }

            fn SetNavigationRoot(&self, psi: Ref<IShellItem>) -> Result<()> {
                unsafe { self.state.dialog2()?.SetNavigationRoot(psi.as_ref()) }
            }
        }

        impl IFileDialogCustomize_Impl for $ty {
            fn EnableOpenDropDown(&self, dwidctl: u32) -> Result<()> {
                self.state.mark_fallback();
                unsafe { self.state.customize()?.EnableOpenDropDown(dwidctl) }
            }
            fn AddMenu(&self, dwidctl: u32, pszlabel: &PCWSTR) -> Result<()> {
                self.state.mark_fallback();
                unsafe { self.state.customize()?.AddMenu(dwidctl, *pszlabel) }
            }
            fn AddPushButton(&self, dwidctl: u32, pszlabel: &PCWSTR) -> Result<()> {
                self.state.mark_fallback();
                unsafe { self.state.customize()?.AddPushButton(dwidctl, *pszlabel) }
            }
            fn AddComboBox(&self, dwidctl: u32) -> Result<()> {
                self.state.mark_fallback();
                unsafe { self.state.customize()?.AddComboBox(dwidctl) }
            }
            fn AddRadioButtonList(&self, dwidctl: u32) -> Result<()> {
                self.state.mark_fallback();
                unsafe { self.state.customize()?.AddRadioButtonList(dwidctl) }
            }
            fn AddCheckButton(&self, dwidctl: u32, pszlabel: &PCWSTR, bchecked: BOOL) -> Result<()> {
                self.state.mark_fallback();
                unsafe { self.state.customize()?.AddCheckButton(dwidctl, *pszlabel, bchecked.as_bool()) }
            }
            fn AddEditBox(&self, dwidctl: u32, psztext: &PCWSTR) -> Result<()> {
                self.state.mark_fallback();
                unsafe { self.state.customize()?.AddEditBox(dwidctl, *psztext) }
            }
            fn AddSeparator(&self, dwidctl: u32) -> Result<()> {
                self.state.mark_fallback();
                unsafe { self.state.customize()?.AddSeparator(dwidctl) }
            }
            fn AddText(&self, dwidctl: u32, psztext: &PCWSTR) -> Result<()> {
                self.state.mark_fallback();
                unsafe { self.state.customize()?.AddText(dwidctl, *psztext) }
            }
            fn SetControlLabel(&self, dwidctl: u32, pszlabel: &PCWSTR) -> Result<()> {
                unsafe { self.state.customize()?.SetControlLabel(dwidctl, *pszlabel) }
            }
            fn GetControlState(&self, dwidctl: u32) -> Result<CDCONTROLSTATEF> {
                unsafe { self.state.customize()?.GetControlState(dwidctl) }
            }
            fn SetControlState(&self, dwidctl: u32, dwstate: CDCONTROLSTATEF) -> Result<()> {
                unsafe { self.state.customize()?.SetControlState(dwidctl, dwstate) }
            }
            fn GetEditBoxText(&self, dwidctl: u32) -> Result<*mut u16> {
                unsafe { self.state.customize()?.GetEditBoxText(dwidctl) }
            }
            fn SetEditBoxText(&self, dwidctl: u32, psztext: &PCWSTR) -> Result<()> {
                unsafe { self.state.customize()?.SetEditBoxText(dwidctl, *psztext) }
            }
            fn GetCheckButtonState(&self, dwidctl: u32) -> Result<BOOL> {
                unsafe { self.state.customize()?.GetCheckButtonState(dwidctl).map(BOOL::from) }
            }
            fn SetCheckButtonState(&self, dwidctl: u32, bchecked: BOOL) -> Result<()> {
                unsafe { self.state.customize()?.SetCheckButtonState(dwidctl, bchecked.as_bool()) }
            }
            fn AddControlItem(&self, dwidctl: u32, dwiditem: u32, pszlabel: &PCWSTR) -> Result<()> {
                unsafe { self.state.customize()?.AddControlItem(dwidctl, dwiditem, *pszlabel) }
            }
            fn RemoveControlItem(&self, dwidctl: u32, dwiditem: u32) -> Result<()> {
                unsafe { self.state.customize()?.RemoveControlItem(dwidctl, dwiditem) }
            }
            fn RemoveAllControlItems(&self, dwidctl: u32) -> Result<()> {
                unsafe { self.state.customize()?.RemoveAllControlItems(dwidctl) }
            }
            fn GetControlItemState(&self, dwidctl: u32, dwiditem: u32) -> Result<CDCONTROLSTATEF> {
                unsafe { self.state.customize()?.GetControlItemState(dwidctl, dwiditem) }
            }
            fn SetControlItemState(&self, dwidctl: u32, dwiditem: u32, dwstate: CDCONTROLSTATEF) -> Result<()> {
                unsafe { self.state.customize()?.SetControlItemState(dwidctl, dwiditem, dwstate) }
            }
            fn GetSelectedControlItem(&self, dwidctl: u32) -> Result<u32> {
                unsafe { self.state.customize()?.GetSelectedControlItem(dwidctl) }
            }
            fn SetSelectedControlItem(&self, dwidctl: u32, dwiditem: u32) -> Result<()> {
                unsafe { self.state.customize()?.SetSelectedControlItem(dwidctl, dwiditem) }
            }
            fn StartVisualGroup(&self, dwidctl: u32, pszlabel: &PCWSTR) -> Result<()> {
                self.state.mark_fallback();
                unsafe { self.state.customize()?.StartVisualGroup(dwidctl, *pszlabel) }
            }
            fn EndVisualGroup(&self) -> Result<()> {
                unsafe { self.state.customize()?.EndVisualGroup() }
            }
            fn MakeProminent(&self, dwidctl: u32) -> Result<()> {
                unsafe { self.state.customize()?.MakeProminent(dwidctl) }
            }
            fn SetControlItemText(&self, dwidctl: u32, dwiditem: u32, pszlabel: &PCWSTR) -> Result<()> {
                unsafe { self.state.customize()?.SetControlItemText(dwidctl, dwiditem, *pszlabel) }
            }
        }
    };
}

#[implement(IFileOpenDialog, IFileDialog2, IFileDialogCustomize)]
struct OpenProxy {
    state: DialogState,
    open: IFileOpenDialog,
}

impl OpenProxy {
    fn new(base: IFileDialog, open: IFileOpenDialog) -> Self {
        OBJ_COUNT.fetch_add(1, Relaxed);
        Self {
            state: DialogState::new(base, false),
            open,
        }
    }
}

impl Drop for OpenProxy {
    fn drop(&mut self) {
        OBJ_COUNT.fetch_sub(1, Relaxed);
    }
}

impl_file_dialog_common!(OpenProxy_Impl);

impl IFileOpenDialog_Impl for OpenProxy_Impl {
    fn GetResults(&self) -> Result<IShellItemArray> {
        if let Ok(g) = self.state.inner.lock() {
            if g.used_custom {
                return paths_to_shell_item_array(&g.picked_paths);
            }
        }
        unsafe { self.open.GetResults() }
    }

    fn GetSelectedItems(&self) -> Result<IShellItemArray> {
        if let Ok(g) = self.state.inner.lock() {
            if g.used_custom {
                return paths_to_shell_item_array(&g.picked_paths);
            }
        }
        unsafe { self.open.GetSelectedItems() }
    }
}

#[implement(IFileSaveDialog, IFileDialog2, IFileDialogCustomize)]
struct SaveProxy {
    state: DialogState,
    save: IFileSaveDialog,
}

impl SaveProxy {
    fn new(base: IFileDialog, save: IFileSaveDialog) -> Self {
        OBJ_COUNT.fetch_add(1, Relaxed);
        Self {
            state: DialogState::new(base, true),
            save,
        }
    }
}

impl Drop for SaveProxy {
    fn drop(&mut self) {
        OBJ_COUNT.fetch_sub(1, Relaxed);
    }
}

impl_file_dialog_common!(SaveProxy_Impl);

impl IFileSaveDialog_Impl for SaveProxy_Impl {
    fn SetSaveAsItem(&self, psi: Ref<IShellItem>) -> Result<()> {
        if let Some(p) = shell_item_path(&psi) {
            let path = PathBuf::from(&p);
            if let Ok(mut g) = self.state.inner.lock() {
                if let Some(parent) = path.parent() {
                    g.folder = parent.to_string_lossy().into_owned();
                }
                if let Some(name) = path.file_name() {
                    g.initial_name = name.to_string_lossy().into_owned();
                }
            }
        }
        unsafe { self.save.SetSaveAsItem(psi.as_ref()) }
    }

    fn SetProperties(&self, pstore: Ref<IPropertyStore>) -> Result<()> {
        self.state.mark_fallback();
        unsafe { self.save.SetProperties(pstore.as_ref()) }
    }

    fn SetCollectedProperties(
        &self,
        plist: Ref<IPropertyDescriptionList>,
        fappenddefault: BOOL,
    ) -> Result<()> {
        self.state.mark_fallback();
        unsafe { self.save.SetCollectedProperties(plist.as_ref(), fappenddefault.as_bool()) }
    }

    fn GetProperties(&self) -> Result<IPropertyStore> {
        unsafe { self.save.GetProperties() }
    }

    fn ApplyProperties(
        &self,
        psi: Ref<IShellItem>,
        pstore: Ref<IPropertyStore>,
        hwnd: HWND,
        psink: Ref<IFileOperationProgressSink>,
    ) -> Result<()> {
        unsafe { self.save.ApplyProperties(psi.as_ref(), pstore.as_ref(), hwnd, psink.as_ref()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mru_key_formats_guid_stably() {
        let g = GUID::from_u128(0x12345678_9abc_def0_1122_334455667788);
        assert_eq!(mru_key_name(&g), "12345678-9abc-def0-1122-334455667788");
    }

    #[test]
    fn shell_item_round_trips_existing_and_non_existing_paths() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        let existing = std::env::temp_dir();
        let item = path_to_shell_item(&existing.to_string_lossy()).unwrap();
        let pw = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH).unwrap() };
        let got = unsafe { pw.to_string().unwrap() };
        unsafe { CoTaskMemFree(Some(pw.0 as *const c_void)) };
        assert!(!got.is_empty());

        let new_file = existing.join("rx-nonexistent-save-target-12345.txt");
        let item2 = path_to_shell_item(&new_file.to_string_lossy()).unwrap();
        let pw2 = unsafe { item2.GetDisplayName(SIGDN_FILESYSPATH).unwrap() };
        let got2 = unsafe { pw2.to_string().unwrap() };
        unsafe { CoTaskMemFree(Some(pw2.0 as *const c_void)) };
        assert_eq!(PathBuf::from(got2), new_file);
    }
}
