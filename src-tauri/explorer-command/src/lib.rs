//! Comando "Abrir com Umbra" para o menu de contexto moderno do Windows 11.
//!
//! A DLL fica em `<instalacao>\appx\umbra_explorer_command.dll` e abre `<instalacao>\umbra.exe`.
//! Toda borda COM roda dentro de `catch_unwind`: um panico vira `E_FAIL` e nunca derruba o Explorer.
#![cfg(windows)]

use std::ffi::{c_void, OsString};
use std::os::windows::ffi::OsStringExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicIsize, AtomicPtr, Ordering};

use windows::core::{Interface, BOOL, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_NOTIMPL, E_POINTER, HMODULE,
    S_FALSE, S_OK,
};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::Win32::UI::Shell::{
    IEnumExplorerCommand, IExplorerCommand, IExplorerCommand_Impl, IShellItemArray, SHStrDupW,
    ECF_DEFAULT, ECS_ENABLED, SIGDN_FILESYSPATH,
};
use windows_core::{implement, IUnknown, Ref};

/// CLSID do comando (igual ao do AppxManifest.xml).
const CLSID_UMBRA_COMMAND: GUID = GUID::from_u128(0x7097A35F_2837_40BF_9259_68A6E84EF60C);

/// Maximo de itens abertos por invocacao.
const MAX_ITEMS: u32 = 10;

/// LANG_PORTUGUESE (id primario de idioma).
const LANG_PORTUGUESE: u16 = 0x16;

static MODULE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// Objetos vivos + travas do servidor, para `DllCanUnloadNow`.
static LIVE: AtomicIsize = AtomicIsize::new(0);

/// Executa `f` contendo panicos: devolve `E_FAIL` se houver.
fn guard<T>(f: impl FnOnce() -> windows_core::Result<T>) -> windows_core::Result<T> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(_) => Err(E_FAIL.into()),
    }
}

/// Versao de `guard` para funcoes que devolvem `HRESULT` direto.
fn guard_hr(f: impl FnOnce() -> HRESULT) -> HRESULT {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(E_FAIL)
}

fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Caminho completo da DLL (sem I/O alem de GetModuleFileNameW).
fn module_path() -> Option<PathBuf> {
    let raw = MODULE.load(Ordering::Acquire);
    if raw.is_null() {
        return None;
    }
    let hmodule = HMODULE(raw);
    let mut size = 512usize;
    while size <= 32768 {
        let mut buf = vec![0u16; size];
        let n = unsafe { GetModuleFileNameW(Some(hmodule), &mut buf) } as usize;
        if n == 0 {
            return None;
        }
        if n < size {
            return Some(PathBuf::from(OsString::from_wide(&buf[..n])));
        }
        // Truncado: tenta com buffer maior.
        size *= 2;
    }
    None
}

/// `<pasta da DLL>\..\umbra.exe` (a DLL fica em `<instalacao>\appx\`).
fn umbra_exe() -> Option<PathBuf> {
    let dll = module_path()?;
    let appx_dir = dll.parent()?;
    let install_dir = appx_dir.parent()?;
    Some(install_dir.join("umbra.exe"))
}

fn alloc_pwstr(s: &str) -> windows_core::Result<PWSTR> {
    let wide = to_wide_nul(s);
    // SHStrDupW aloca com CoTaskMemAlloc, como o Explorer espera.
    unsafe { SHStrDupW(PCWSTR(wide.as_ptr())) }
}

#[implement(IExplorerCommand)]
struct UmbraCommand;

impl UmbraCommand {
    fn new() -> Self {
        LIVE.fetch_add(1, Ordering::SeqCst);
        UmbraCommand
    }
}

impl Drop for UmbraCommand {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

#[allow(non_snake_case)]
impl IExplorerCommand_Impl for UmbraCommand_Impl {
    fn GetTitle(&self, _items: Ref<IShellItemArray>) -> windows_core::Result<PWSTR> {
        guard(|| {
            let lang = unsafe { GetUserDefaultUILanguage() } & 0x3FF;
            let title = if lang == LANG_PORTUGUESE {
                "Abrir com Umbra"
            } else {
                "Open with Umbra"
            };
            alloc_pwstr(title)
        })
    }

    fn GetIcon(&self, _items: Ref<IShellItemArray>) -> windows_core::Result<PWSTR> {
        guard(|| {
            let exe = umbra_exe().ok_or_else(|| windows_core::Error::from(E_FAIL))?;
            alloc_pwstr(&format!("\"{}\",0", exe.display()))
        })
    }

    fn GetToolTip(&self, _items: Ref<IShellItemArray>) -> windows_core::Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalName(&self) -> windows_core::Result<GUID> {
        Err(E_NOTIMPL.into())
    }

    fn GetState(&self, _items: Ref<IShellItemArray>, _ok_to_be_slow: BOOL) -> windows_core::Result<u32> {
        Ok(ECS_ENABLED.0 as u32)
    }

    fn Invoke(&self, items: Ref<IShellItemArray>, _bind_ctx: Ref<IBindCtx>) -> windows_core::Result<()> {
        guard(|| {
            let array = items.ok().map_err(|_| windows_core::Error::from(E_POINTER))?;
            let exe = umbra_exe().ok_or_else(|| windows_core::Error::from(E_FAIL))?;
            let count = unsafe { array.GetCount() }?.min(MAX_ITEMS);
            for i in 0..count {
                // Falha em um item nao impede os demais.
                let Ok(item) = (unsafe { array.GetItemAt(i) }) else {
                    continue;
                };
                let Ok(name) = (unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }) else {
                    continue;
                };
                let path = OsString::from_wide(unsafe { name.as_wide() });
                unsafe { CoTaskMemFree(Some(name.0 as *const c_void)) };
                let _ = Command::new(&exe).arg(path).spawn();
            }
            Ok(())
        })
    }

    fn GetFlags(&self) -> windows_core::Result<u32> {
        Ok(ECF_DEFAULT.0 as u32)
    }

    fn EnumSubCommands(&self) -> windows_core::Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }
}

#[implement(windows::Win32::System::Com::IClassFactory)]
struct UmbraFactory;

impl UmbraFactory {
    fn new() -> Self {
        LIVE.fetch_add(1, Ordering::SeqCst);
        UmbraFactory
    }
}

impl Drop for UmbraFactory {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

#[allow(non_snake_case)]
impl windows::Win32::System::Com::IClassFactory_Impl for UmbraFactory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        riid: *const GUID,
        object: *mut *mut c_void,
    ) -> windows_core::Result<()> {
        guard(|| {
            if riid.is_null() || object.is_null() {
                return Err(E_POINTER.into());
            }
            unsafe { *object = std::ptr::null_mut() };
            if !outer.is_null() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let command: IExplorerCommand = UmbraCommand::new().into();
            unsafe { command.query(riid, object) }.ok()
        })
    }

    fn LockServer(&self, lock: BOOL) -> windows_core::Result<()> {
        if lock.as_bool() {
            LIVE.fetch_add(1, Ordering::SeqCst);
        } else {
            LIVE.fetch_sub(1, Ordering::SeqCst);
        }
        Ok(())
    }
}

/// # Safety
/// Chamada pelo COM com ponteiros validos (ou nulos, tratados aqui).
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    guard_hr(|| {
        if rclsid.is_null() || riid.is_null() || ppv.is_null() {
            return E_POINTER;
        }
        unsafe { *ppv = std::ptr::null_mut() };
        if unsafe { *rclsid } != CLSID_UMBRA_COMMAND {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: windows::Win32::System::Com::IClassFactory = UmbraFactory::new().into();
        unsafe { factory.query(riid, ppv) }
    })
}

/// # Safety
/// Chamada pelo COM.
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    guard_hr(|| {
        if LIVE.load(Ordering::SeqCst) <= 0 {
            S_OK
        } else {
            S_FALSE
        }
    })
}

#[no_mangle]
pub extern "system" fn DllMain(hinstance: HMODULE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        MODULE.store(hinstance.0, Ordering::Release);
    }
    BOOL(1)
}
