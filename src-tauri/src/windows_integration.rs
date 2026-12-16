//! Integração com o Explorer do Windows: menu de contexto ("Abrir com
//! Umbra" em pastas) e associação de arquivo (`.md` na lista "Abrir com").
//!
//! Tudo em `HKEY_CURRENT_USER\Software\Classes` — por usuário, sem exigir
//! administrador, e completamente reversível (o "desativar" apaga
//! exatamente as chaves que o "ativar" criou). Compilado só no Windows;
//! `lib.rs` expõe stubs nas outras plataformas.

use std::env;
use winreg::enums::*;
use winreg::RegKey;
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

const CONTEXT_MENU_LABEL: &str = "Abrir com Umbra";
const PROG_ID: &str = "Umbra.md";
const PROG_ID_TXT: &str = "Umbra.txt";

fn exe_path() -> Result<String, String> {
    env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .map_err(|e| format!("Não foi possível localizar o executável: {e}"))
}

fn classes_root() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}

/// Avisa o Explorer que associações de arquivo/menu de contexto mudaram —
/// sem isso, o Windows mantém o cache antigo (nem o "Abrir com" nem a lista
/// de apps padrão em Configurações refletem a mudança até um logoff).
fn notify_shell_changed() {
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}

// --- Menu de contexto em pastas ----------------------------------------

/// `(subchave em Software\Classes, argumento passado ao executável)` — uma
/// entrada para o clique com o botão direito numa pasta, outra para o
/// clique no fundo vazio de uma pasta já aberta.
const CONTEXT_MENU_KEYS: [(&str, &str); 2] = [
    ("Directory\\shell\\Umbra", "%1"),
    ("Directory\\Background\\shell\\Umbra", "%V")
];

/// Build mínimo do Windows 11; abaixo disso o menu moderno não existe.
const WIN11_MIN_BUILD: u32 = 22000;
/// Nome de identidade do pacote sparse (`Identity Name` do AppxManifest).
const PACKAGE_NAME: &str = "Umbra.Editor";
/// Marcador em HKCU: existe quando o pacote moderno foi registrado por nós.
/// Permite `context_menu_enabled()` sem rodar PowerShell.
const MODERN_MARKER_KEY: &str = "Software\\Umbra\\ContextMenuModern";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Extensões que ganham "Abrir com Umbra" no menu clássico (Markdown e texto
/// comum). Manter em sincronia com `desktop5:ItemType` do AppxManifest.xml.
const FILE_MENU_EXTENSIONS: &[&str] = &[
    "md", "markdown", "txt", "log", "csv", "json", "yaml", "yml", "toml", "xml", "ini", "conf", "cfg",
];

/// Build do Windows lida de `CurrentBuildNumber` (string no registro).
fn windows_build() -> Option<u32> {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion")
        .ok()?
        .get_value::<String, _>("CurrentBuildNumber")
        .ok()?
        .trim()
        .parse()
        .ok()
}

fn classic_entries() -> Vec<(String, &'static str)> {
    CONTEXT_MENU_KEYS
        .into_iter()
        .map(|(k, a)| (k.to_string(), a))
        .chain(
            FILE_MENU_EXTENSIONS
                .iter()
                .map(|ext| (format!("SystemFileAssociations\\.{ext}\\shell\\Umbra"), "%1")),
        )
        .collect()
}

fn write_classic_menu(exe: &str) -> Result<(), String> {
    let hkcu = classes_root();
    for (key_path, arg) in classic_entries() {
        let full = format!("Software\\Classes\\{key_path}");
        let (key, _) = hkcu.create_subkey(&full).map_err(|e| e.to_string())?;
        key.set_value("", &CONTEXT_MENU_LABEL).map_err(|e| e.to_string())?;
        key.set_value("Icon", &format!("\"{exe}\"")).map_err(|e| e.to_string())?;
        let (cmd, _) = key.create_subkey("command").map_err(|e| e.to_string())?;
        cmd.set_value("", &format!("\"{exe}\" \"{arg}\"")).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn remove_classic_menu() {
    let hkcu = classes_root();
    for (key_path, _) in classic_entries() {
        let _ = hkcu.delete_subkey_all(format!("Software\\Classes\\{key_path}"));
    }
}

/// Escapa um valor para dentro de aspas simples do PowerShell. Além do
/// apóstrofo ASCII, o PowerShell trata as aspas tipográficas simples como
/// delimitadores, então todas são dobradas.
fn ps_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        out.push(c);
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

/// Roda um comando PowerShell oculto. `Ok(())` se saiu com código 0; `Err`
/// traz stdout+stderr (para identificar códigos como `0x800B0109`).
fn run_powershell(script: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    let output = Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Não foi possível executar o PowerShell: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let mut text = String::from_utf8_lossy(&output.stderr).to_string();
        text.push('\n');
        text.push_str(&String::from_utf8_lossy(&output.stdout));
        Err(text)
    }
}

fn remove_modern_package() {
    let script = format!(
        "$ErrorActionPreference='SilentlyContinue'; Get-AppxPackage -Name {} | Remove-AppxPackage",
        ps_quote(PACKAGE_NAME)
    );
    let _ = run_powershell(&script);
    let _ = classes_root().delete_subkey_all(MODERN_MARKER_KEY);
}

fn add_modern_package(msix: &str, exe_dir: &str) -> Result<(), String> {
    let script = format!(
        "$ErrorActionPreference='Stop'; Add-AppxPackage -Path {} -ExternalLocation {}",
        ps_quote(msix),
        ps_quote(exe_dir)
    );
    run_powershell(&script)
}

/// Traduz o erro do `Add-AppxPackage` numa mensagem legível.
fn modern_failure_warning(detail: &str) -> String {
    if detail.contains("0x800B0109") || detail.contains("0x800b0109") {
        "Menu moderno indisponível: o certificado do Umbra precisa ser confiável na máquina (rode scripts/dev-cert.ps1 como administrador); usando o menu clássico."
            .to_string()
    } else {
        let first = detail
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("erro desconhecido");
        let short: String = first.chars().take(200).collect();
        format!("Menu moderno indisponível: não foi possível registrar o pacote ({short}); usando o menu clássico.")
    }
}

/// Liga/desliga o menu de contexto. No `Ok`, o `Option<String>` é um aviso
/// (o menu clássico foi mantido porque o moderno falhou).
pub fn set_context_menu(enabled: bool) -> Result<Option<String>, String> {
    if !enabled {
        remove_modern_package();
        remove_classic_menu();
        notify_shell_changed();
        return Ok(None);
    }

    let exe = exe_path()?;
    write_classic_menu(&exe)?;

    let mut warning = None;
    if windows_build().is_some_and(|b| b >= WIN11_MIN_BUILD) {
        let exe_dir = env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .map(|d| d.to_string_lossy().trim_start_matches("\\\\?\\").to_string());
        match exe_dir {
            Some(dir) => {
                let msix = format!("{}\\appx\\umbra-context.msix", dir.trim_end_matches('\\'));
                if std::path::Path::new(&msix).is_file() {
                    remove_modern_package();
                    match add_modern_package(&msix, &dir) {
                        Ok(()) => {
                            // Pacote ativo: apaga o clássico para não duplicar
                            // o item em "Mostrar mais opções".
                            remove_classic_menu();
                            if let Ok((key, _)) = classes_root().create_subkey(MODERN_MARKER_KEY) {
                                let _ = key.set_value("", &"1");
                            }
                        }
                        Err(detail) => warning = Some(modern_failure_warning(&detail)),
                    }
                } else {
                    warning = Some(
                        "Menu moderno indisponível: pacote do menu não encontrado nesta instalação; usando o menu clássico."
                            .to_string(),
                    );
                }
            }
            None => {}
        }
    }
    notify_shell_changed();
    Ok(warning)
}

/// Barato: só registro (chave clássica ou marcador do pacote moderno).
pub fn context_menu_enabled() -> bool {
    let hkcu = classes_root();
    hkcu.open_subkey(MODERN_MARKER_KEY).is_ok()
        || hkcu.open_subkey("Software\\Classes\\Directory\\shell\\Umbra").is_ok()
}

// --- Associação de arquivo (.md) ---------------------------------------

pub fn set_file_association(enabled: bool) -> Result<(), String> {
    let hkcu = classes_root();
    if enabled {
        let exe = exe_path()?;
        let (prog, _) = hkcu
            .create_subkey(format!("Software\\Classes\\{PROG_ID}"))
            .map_err(|e| e.to_string())?;
        prog.set_value("", &"Documento Markdown").map_err(|e| e.to_string())?;
        let (icon, _) = prog.create_subkey("DefaultIcon").map_err(|e| e.to_string())?;
        icon.set_value("", &format!("\"{exe}\",0")).map_err(|e| e.to_string())?;
        let (cmd, _) = prog.create_subkey("shell\\open\\command").map_err(|e| e.to_string())?;
        cmd.set_value("", &format!("\"{exe}\" \"%1\"")).map_err(|e| e.to_string())?;

        let (ext, _) = hkcu
            .create_subkey("Software\\Classes\\.md\\OpenWithProgids")
            .map_err(|e| e.to_string())?;
        ext.set_value(PROG_ID, &"").map_err(|e| e.to_string())?;

        let (prog_txt, _) = hkcu
            .create_subkey(format!("Software\\Classes\\{PROG_ID_TXT}"))
            .map_err(|e| e.to_string())?;
        prog_txt.set_value("", &"Documento de texto").map_err(|e| e.to_string())?;
        let (icon_txt, _) = prog_txt.create_subkey("DefaultIcon").map_err(|e| e.to_string())?;
        icon_txt.set_value("", &format!("\"{exe}\",0")).map_err(|e| e.to_string())?;
        let (cmd_txt, _) = prog_txt.create_subkey("shell\\open\\command").map_err(|e| e.to_string())?;
        cmd_txt.set_value("", &format!("\"{exe}\" \"%1\"")).map_err(|e| e.to_string())?;

        let (ext_txt, _) = hkcu
            .create_subkey("Software\\Classes\\.txt\\OpenWithProgids")
            .map_err(|e| e.to_string())?;
        ext_txt.set_value(PROG_ID_TXT, &"").map_err(|e| e.to_string())?;
    } else {
        if let Ok(ext) =
            hkcu.open_subkey_with_flags("Software\\Classes\\.md\\OpenWithProgids", KEY_SET_VALUE)
        {
            let _ = ext.delete_value(PROG_ID);
        }
        let _ = hkcu.delete_subkey_all(format!("Software\\Classes\\{PROG_ID}"));
        if let Ok(ext) =
            hkcu.open_subkey_with_flags("Software\\Classes\\.txt\\OpenWithProgids", KEY_SET_VALUE)
        {
            let _ = ext.delete_value(PROG_ID_TXT);
        }
        let _ = hkcu.delete_subkey_all(format!("Software\\Classes\\{PROG_ID_TXT}"));
    }
    notify_shell_changed();
    Ok(())
}

pub fn file_association_enabled() -> bool {
    classes_root()
        .open_subkey(format!("Software\\Classes\\{PROG_ID}"))
        .is_ok()
}
