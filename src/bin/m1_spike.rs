use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use sevenz_rust2::{ArchiveReader, Password};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let command = args.next().ok_or("usage: m1_spike <list|extract> ...")?;

    match command.as_str() {
        "list" => {
            let archive = args.next().ok_or("list: archive path required")?;
            let password = args.next().unwrap_or_default();
            let reader = ArchiveReader::open(&archive, Password::new(&password))?;
            let archive_info = reader.archive();
            println!(
                "solid={} files={}",
                archive_info.is_solid,
                archive_info.files.len()
            );
            for (index, entry) in archive_info.files.iter().enumerate() {
                let kind = if entry.is_directory { "D" } else { "F" };
                println!(
                    "{kind}\t{}\t{}\tencrypted={}",
                    entry.size,
                    entry.name,
                    archive_info.is_file_encrypted(index)
                );
            }
        }
        "extract" => {
            let archive = args.next().ok_or("extract: archive path required")?;
            let destination = args.next().ok_or("extract: destination required")?;
            let password = args.next().unwrap_or_default();

            let destination = PathBuf::from(destination);
            fs::create_dir_all(&destination)?;

            let mut reader = ArchiveReader::open(&archive, Password::new(&password))?;
            let mut count = 0usize;
            reader.for_each_entries(|entry, data| {
                let output =
                    safe_join(&destination, &entry.name).map_err(sevenz_rust2::Error::from)?;
                if entry.is_directory {
                    fs::create_dir_all(&output)?;
                } else {
                    if let Some(parent) = output.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    let mut file = fs::File::create(&output)?;
                    io::copy(data, &mut file)?;
                }
                count += 1;
                Ok(true)
            })?;
            println!("extracted {count} entries");
        }
        other => return Err(format!("unknown command: {other}").into()),
    }

    Ok(())
}

fn safe_join(destination: &Path, name: &str) -> Result<PathBuf, io::Error> {
    let mut output = destination.to_path_buf();
    for component in Path::new(name).components() {
        match component {
            Component::Normal(part) => output.push(part),
            Component::CurDir => {}
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("unsafe archive path: {name}"),
                ));
            }
        }
    }
    Ok(output)
}
