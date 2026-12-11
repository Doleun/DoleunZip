use std::path::Path;

use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const ZIP_VERB: &str = r"Software\Classes\SystemFileAssociations\.zip\shell\DoleunZip.Extract";

pub fn register_zip_extract(exe: &Path) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(ZIP_VERB)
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

pub fn unregister_zip_extract() -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    match hkcu.delete_subkey_all(ZIP_VERB) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("우클릭 메뉴를 지우지 못했습니다: {error}")),
    }
}

pub fn is_registered() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(ZIP_VERB)
        .is_ok()
}
