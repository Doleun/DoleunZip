use std::path::Path;

use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const ZIP_VERB: &str = r"Software\Classes\SystemFileAssociations\.zip\shell\DoleunZip.Extract";
const SEVENZ_VERB: &str = r"Software\Classes\SystemFileAssociations\.7z\shell\DoleunZip.Extract";
const COMPRESS_VERB: &str = r"Software\Classes\AllFileSystemObjects\shell\DoleunZip.Compress";

pub fn register_all(exe: &Path) -> Result<(), String> {
    register_extract(ZIP_VERB, exe)?;
    register_extract(SEVENZ_VERB, exe)?;
    register_compress(exe)
}

pub fn unregister_all() -> Result<(), String> {
    unregister_key(ZIP_VERB)?;
    unregister_key(SEVENZ_VERB)?;
    unregister_key(COMPRESS_VERB)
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
    let command = format!("\"{}\" --extract %*", exe.display());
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
    let command = format!("\"{}\" --compress %*", exe.display());
    command_key
        .set_value("", &command)
        .map_err(|error| format!("압축 명령을 쓰지 못했습니다: {error}"))?;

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
}
