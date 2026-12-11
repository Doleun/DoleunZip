use std::path::Path;

use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const ZIP_VERB: &str = r"Software\Classes\SystemFileAssociations\.zip\shell\DoleunZip.Extract";
const SEVENZ_VERB: &str = r"Software\Classes\SystemFileAssociations\.7z\shell\DoleunZip.Extract";
const COMPRESS_VERB: &str = r"Software\Classes\AllFileSystemObjects\shell\DoleunZip.Compress";
const COMPRESS_NOW_VERB: &str =
    r"Software\Classes\AllFileSystemObjects\shell\DoleunZip.CompressNow";
const COMPRESS_NOW_LEGACY: &str =
    r"Software\Classes\Directory\shell\DoleunZip.CompressNow";
const ZIP_EXT: &str = r"Software\Classes\.zip";
const ZIP_PROGID: &str = "DoleunZip.zip";
const ZIP_CLASS: &str = r"Software\Classes\DoleunZip.zip";
const ZIP_APP: &str = r"Software\Classes\Applications\doleunzip.exe";

pub fn register_all(exe: &Path) -> Result<(), String> {
    let _ = unregister_key(COMPRESS_NOW_LEGACY);
    register_extract(ZIP_VERB, exe)?;
    register_extract(SEVENZ_VERB, exe)?;
    register_compress(exe)?;
    register_compress_now(exe)
}

pub fn unregister_all() -> Result<(), String> {
    unregister_key(ZIP_VERB)?;
    unregister_key(SEVENZ_VERB)?;
    unregister_key(COMPRESS_VERB)?;
    unregister_key(COMPRESS_NOW_VERB)?;
    unregister_key(COMPRESS_NOW_LEGACY)
}

pub fn register_zip_association(exe: &Path) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    let (extension, _) = hkcu
        .create_subkey(ZIP_EXT)
        .map_err(|error| format!(".zip 연결 키를 만들지 못했습니다: {error}"))?;
    extension
        .set_value("", &ZIP_PROGID)
        .map_err(|error| format!(".zip 연결 값을 쓰지 못했습니다: {error}"))?;

    let (class, _) = hkcu
        .create_subkey(ZIP_CLASS)
        .map_err(|error| format!(".zip 연결 클래스를 만들지 못했습니다: {error}"))?;
    class
        .set_value("", &"ZIP 압축 파일")
        .map_err(|error| format!(".zip 연결 이름을 쓰지 못했습니다: {error}"))?;

    let (icon, _) = class
        .create_subkey("DefaultIcon")
        .map_err(|error| format!(".zip 아이콘 키를 만들지 못했습니다: {error}"))?;
    icon.set_value("", &format!("\"{}\",0", exe.display()))
        .map_err(|error| format!(".zip 아이콘을 쓰지 못했습니다: {error}"))?;

    let (command, _) = class
        .create_subkey(r"shell\open\command")
        .map_err(|error| format!(".zip 실행 명령 키를 만들지 못했습니다: {error}"))?;
    command
        .set_value("", &format!("\"{}\" \"%1\"", exe.display()))
        .map_err(|error| format!(".zip 실행 명령을 쓰지 못했습니다: {error}"))?;

    let (open_with, _) = hkcu
        .create_subkey(r"Software\Classes\.zip\OpenWithProgids")
        .map_err(|error| format!(".zip 연결 후보 키를 만들지 못했습니다: {error}"))?;
    open_with
        .set_value(ZIP_PROGID, &"")
        .map_err(|error| format!(".zip 연결 후보를 쓰지 못했습니다: {error}"))?;

    let (application, _) = hkcu
        .create_subkey(ZIP_APP)
        .map_err(|error| format!("앱 연결 키를 만들지 못했습니다: {error}"))?;
    application
        .set_value("FriendlyAppName", &"DoleunZip")
        .map_err(|error| format!("앱 표시 이름을 쓰지 못했습니다: {error}"))?;
    let (app_icon, _) = application
        .create_subkey("DefaultIcon")
        .map_err(|error| format!("앱 아이콘 키를 만들지 못했습니다: {error}"))?;
    app_icon
        .set_value("", &format!("\"{}\",0", exe.display()))
        .map_err(|error| format!("앱 아이콘을 쓰지 못했습니다: {error}"))?;
    let (app_command, _) = application
        .create_subkey(r"shell\open\command")
        .map_err(|error| format!("앱 실행 명령 키를 만들지 못했습니다: {error}"))?;
    app_command
        .set_value("", &format!("\"{}\" \"%1\"", exe.display()))
        .map_err(|error| format!("앱 실행 명령을 쓰지 못했습니다: {error}"))?;
    let (supported, _) = application
        .create_subkey("SupportedTypes")
        .map_err(|error| format!("앱 지원 형식 키를 만들지 못했습니다: {error}"))?;
    supported
        .set_value(".zip", &"")
        .map_err(|error| format!("앱 지원 형식을 쓰지 못했습니다: {error}"))?;

    Ok(())
}

pub fn unregister_zip_association() -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    if let Ok(extension) = hkcu.open_subkey(ZIP_EXT) {
        let current: String = extension.get_value("").unwrap_or_default();
        if current.eq_ignore_ascii_case(ZIP_PROGID) {
            let _ = extension.delete_value("");
        }
    }
    if let Ok(open_with) = hkcu.open_subkey(r"Software\Classes\.zip\OpenWithProgids") {
        let _ = open_with.delete_value(ZIP_PROGID);
    }

    for key in [ZIP_CLASS, ZIP_APP] {
        match hkcu.delete_subkey_all(key) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(".zip 연결을 지우지 못했습니다: {error}"));
            }
        }
    }
    Ok(())
}

pub fn is_zip_associated() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    hkcu.open_subkey(format!(r"{ZIP_APP}\shell\open\command"))
        .is_ok()
}

fn register_extract(key_path: &str, exe: &Path) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(key_path)
        .map_err(|error| format!("우클릭 메뉴 키를 만들지 못했습니다: {error}"))?;

    key.set_value("MUIVerb", &"여기에 풀기")
        .map_err(|error| format!("우클릭 메뉴 이름을 쓰지 못했습니다: {error}"))?;
    key.set_value("Icon", &exe.to_string_lossy().to_string())
        .map_err(|error| format!("우클릭 메뉴 아이콘을 쓰지 못했습니다: {error}"))?;
    key.set_value("MultiSelectModel", &"Player")
        .map_err(|error| format!("다중 선택 설정을 쓰지 못했습니다: {error}"))?;

    let (command_key, _) = key
        .create_subkey("command")
        .map_err(|error| format!("우클릭 명령 키를 만들지 못했습니다: {error}"))?;
    let command = format!("\"{}\" --extract \"%1\" %*", exe.display());
    command_key
        .set_value("", &command)
        .map_err(|error| format!("우클릭 명령을 쓰지 못했습니다: {error}"))?;

    Ok(())
}

pub fn register_compress(exe: &Path) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(COMPRESS_VERB)
        .map_err(|error| format!("압축 메뉴 키를 만들지 못했습니다: {error}"))?;

    key.set_value("MUIVerb", &"DoleunZip으로 압축")
        .map_err(|error| format!("압축 메뉴 이름을 쓰지 못했습니다: {error}"))?;
    key.set_value("Icon", &exe.to_string_lossy().to_string())
        .map_err(|error| format!("압축 메뉴 아이콘을 쓰지 못했습니다: {error}"))?;
    key.set_value("MultiSelectModel", &"Player")
        .map_err(|error| format!("다중 선택 설정을 쓰지 못했습니다: {error}"))?;

    let (command_key, _) = key
        .create_subkey("command")
        .map_err(|error| format!("압축 명령 키를 만들지 못했습니다: {error}"))?;
    let command = format!("\"{}\" --compress \"%1\" %*", exe.display());
    command_key
        .set_value("", &command)
        .map_err(|error| format!("압축 명령을 쓰지 못했습니다: {error}"))?;

    Ok(())
}

pub fn register_compress_now(exe: &Path) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(COMPRESS_NOW_VERB)
        .map_err(|error| format!("폴더명 압축 메뉴 키를 만들지 못했습니다: {error}"))?;

    key.set_value("MUIVerb", &"폴더명으로 압축")
        .map_err(|error| format!("폴더명 압축 메뉴 이름을 쓰지 못했습니다: {error}"))?;
    key.set_value("Icon", &exe.to_string_lossy().to_string())
        .map_err(|error| format!("폴더명 압축 메뉴 아이콘을 쓰지 못했습니다: {error}"))?;
    key.set_value("MultiSelectModel", &"Player")
        .map_err(|error| format!("다중 선택 설정을 쓰지 못했습니다: {error}"))?;
    key.set_value("AppliesTo", &"System.Kind:=folder")
        .map_err(|error| format!("폴더 전용 조건을 쓰지 못했습니다: {error}"))?;

    let (command_key, _) = key
        .create_subkey("command")
        .map_err(|error| format!("폴더명 압축 명령 키를 만들지 못했습니다: {error}"))?;
    let command = format!("\"{}\" --compress-now \"%1\" %*", exe.display());
    command_key
        .set_value("", &command)
        .map_err(|error| format!("폴더명 압축 명령을 쓰지 못했습니다: {error}"))?;

    Ok(())
}

fn unregister_key(key: &str) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    match hkcu.delete_subkey_all(key) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("우클릭 메뉴를 지우지 못했습니다: {error}")),
    }
}

pub fn is_registered() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    hkcu.open_subkey(ZIP_VERB).is_ok()
        && hkcu.open_subkey(SEVENZ_VERB).is_ok()
        && hkcu.open_subkey(COMPRESS_VERB).is_ok()
        && hkcu.open_subkey(COMPRESS_NOW_VERB).is_ok()
}
