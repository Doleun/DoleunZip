use std::path::{Component, Path, PathBuf};

/// 아카이브 항목 이름을 대상 폴더 기준의 안전한 상대 경로로 바꾼다.
/// `..`, 절대 경로, 드라이브 문자, UNC 경로는 거부한다.
pub fn safe_relative_path(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('\0') {
        return None;
    }

    let mut output = PathBuf::new();
    for component in Path::new(name).components() {
        match component {
            Component::Normal(part) => output.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    if output.as_os_str().is_empty() {
        None
    } else {
        Some(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_normal_paths() {
        assert_eq!(
            safe_relative_path("사진/단체.jpg"),
            Some(PathBuf::from("사진").join("단체.jpg"))
        );
        assert_eq!(
            safe_relative_path("한글 파일.txt"),
            Some(PathBuf::from("한글 파일.txt"))
        );
    }

    #[test]
    fn rejects_escape_paths() {
        assert!(safe_relative_path("../evil.txt").is_none());
        assert!(safe_relative_path("a/../../evil.txt").is_none());
        assert!(safe_relative_path(r"C:\Windows\evil.txt").is_none());
        assert!(safe_relative_path(r"\\server\share\evil.txt").is_none());
        assert!(safe_relative_path("").is_none());
    }
}
