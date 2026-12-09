//! rust-calc: replaces Windows Calculator (calc.exe / CalculatorApp.exe via IFEO and AppKey\18).
use crate::*;

pub(crate) const CALC_IFEO_KEYS: [&str; 2] = [
    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\calc.exe",
    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\CalculatorApp.exe",
];
pub(crate) const CALC_APPKEY: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\AppKey\18";
pub(crate) const CALC_STATE: &str = r"HKLM\SOFTWARE\plugin-launcher\rust-calc";

pub(crate) fn calc_dir() -> PathBuf {
    program_files().join("rust-calc")
}

pub(crate) fn calc_installed() -> bool {
    calc_dir().join("rust-calc.exe").is_file()
}

fn is_ours(v: &str) -> bool {
    v.to_lowercase().contains("rust-calc")
}

pub(crate) fn calc_install() -> Result<(), String> {
    for (i, key) in CALC_IFEO_KEYS.iter().enumerate() {
        let name = format!("Ifeo{i}");
        if let Some(old) = reg_str(key, "Debugger").filter(|d| !is_ours(d) && reg_str(CALC_STATE, &name).is_none()) {
            run("reg", &["add", CALC_STATE, "/v", &name, "/t", "REG_SZ", "/d", &old, "/f"])?;
        }
    }
    if let Some(old) = reg_str(CALC_APPKEY, "ShellExecute").filter(|d| !is_ours(d) && reg_str(CALC_STATE, "AppKey18").is_none()) {
        run("reg", &["add", CALC_STATE, "/v", "AppKey18", "/t", "REG_SZ", "/d", &old, "/f"])?;
    }
    with_payload(&["rust-calc.exe"], |d| {
        let dst = calc_dir().join("rust-calc.exe");
        let _ = run("taskkill", &["/f", "/im", "rust-calc.exe"]);
        fs::create_dir_all(calc_dir()).map_err(|e| e.to_string())?;
        put(&d.join("rust-calc.exe"), &dst)?;
        soft(
            t!(
                "ярлык «WinRust Calculator» в меню Пуск не создан",
                "Start menu shortcut 'WinRust Calculator' was not created",
                ja: "スタート メニューのショートカット 'WinRust Calculator' を作成できませんでした",
                pt: "O atalho 'WinRust Calculator' do menu Iniciar não foi criado",
                zh: "开始菜单快捷方式「WinRust Calculator」未创建"
            ),
            shortcut(&start_lnk("WinRust Calculator"), &dst, ""),
        );
        let cmd = format!("\"{}\"", dst.display());
        for key in CALC_IFEO_KEYS {
            run("reg", &["add", key, "/v", "Debugger", "/t", "REG_SZ", "/d", &cmd, "/f"])?;
        }
        run("reg", &["add", CALC_APPKEY, "/v", "ShellExecute", "/t", "REG_SZ", "/d", &dst.display().to_string(), "/f"])
    })
}

pub(crate) fn calc_uninstall() -> Result<(), String> {
    for (i, key) in CALC_IFEO_KEYS.iter().enumerate() {
        let name = format!("Ifeo{i}");
        match reg_str(CALC_STATE, &name) {
            Some(old) => run("reg", &["add", key, "/v", "Debugger", "/t", "REG_SZ", "/d", &old, "/f"])?,
            None if reg_str(key, "Debugger").is_some_and(|d| is_ours(&d)) => run("reg", &["delete", key, "/v", "Debugger", "/f"])?,
            None => {}
        }
    }
    match reg_str(CALC_STATE, "AppKey18") {
        Some(old) => run("reg", &["add", CALC_APPKEY, "/v", "ShellExecute", "/t", "REG_SZ", "/d", &old, "/f"])?,
        None if reg_str(CALC_APPKEY, "ShellExecute").is_some_and(|d| is_ours(&d)) => run("reg", &["delete", CALC_APPKEY, "/v", "ShellExecute", "/f"])?,
        None => {}
    }
    let _ = run("reg", &["delete", CALC_STATE, "/f"]);
    let _ = fs::remove_file(start_lnk("WinRust Calculator"));
    let _ = run("taskkill", &["/f", "/im", "rust-calc.exe"]);
    let _ = fs::remove_dir_all(calc_dir());
    Ok(())
}
