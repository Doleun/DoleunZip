use std::cmp::Ordering;
use std::path::{Path, PathBuf};

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let value = bytes as f64;
    if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut left = a.chars().peekable();
    let mut right = b.chars().peekable();

    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(left_char), Some(right_char)) => {
                if left_char.is_ascii_digit() && right_char.is_ascii_digit() {
                    let left_number = take_number(&mut left);
                    let right_number = take_number(&mut right);
                    match left_number.cmp(&right_number) {
                        Ordering::Equal => {}
                        other => return other,
                    }
                } else {
                    let left_char = left_char.to_ascii_lowercase();
                    let right_char = right_char.to_ascii_lowercase();
                    match left_char.cmp(&right_char) {
                        Ordering::Equal => {}
                        other => return other,
                    }
                    left.next();
                    right.next();
                }
            }
        }
    }
}

fn take_number(iter: &mut std::iter::Peekable<std::str::Chars<'_>>) -> u128 {
    let mut value = 0u128;
    while let Some(ch) = iter.peek().copied() {
        if let Some(digit) = ch.to_digit(10) {
            value = value.saturating_mul(10).saturating_add(u128::from(digit));
            iter.next();
        } else {
            break;
        }
    }
    value
}

pub fn unique_extract_dir(archive: &Path) -> PathBuf {
    let parent = archive.parent().unwrap_or_else(|| Path::new("."));
    let stem = archive
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("압축 풀기");

    let base = parent.join(stem);
    if !base.exists() {
        return base;
    }

    for index in 2..10_000 {
        let candidate = parent.join(format!("{stem} ({index})"));
        if !candidate.exists() {
            return candidate;
        }
    }

    parent.join(format!("{stem} (새 폴더)"))
}

pub fn unique_zip_destination(location: &Path, name: &str) -> PathBuf {
    let base = location.join(format!("{name}.zip"));
    let first_part = PathBuf::from(format!("{}.001", base.display()));
    if !base.exists() && !first_part.exists() {
        return base;
    }

    for index in 2..10_000 {
        let candidate = location.join(format!("{name} ({index}).zip"));
        let part = PathBuf::from(format!("{}.001", candidate.display()));
        if !candidate.exists() && !part.exists() {
            return candidate;
        }
    }

    location.join(format!("{name} (새 파일).zip"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn sorts_numbers_naturally() {
        assert_eq!(natural_cmp("1.txt", "2.txt"), Ordering::Less);
        assert_eq!(natural_cmp("2.txt", "10.txt"), Ordering::Less);
        assert_eq!(natural_cmp("10.txt", "1.txt"), Ordering::Greater);
        assert_eq!(natural_cmp("A.txt", "a.txt"), Ordering::Equal);
        assert_eq!(natural_cmp("가/2.png", "가/10.png"), Ordering::Less);
    }
}
