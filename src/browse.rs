use std::collections::{HashMap, HashSet};

use crate::archive::Entry;
use crate::util::{format_size, natural_cmp};

#[derive(Debug, Clone)]
pub struct FolderNode {
    pub name: String,
    pub path: String,
    pub children: Vec<FolderNode>,
}

#[derive(Debug, Clone, Default)]
struct FolderStats {
    size: u64,
    compressed_size: u64,
    modified: String,
}

#[derive(Debug, Clone)]
pub struct Row {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub compressed_size: u64,
    pub modified: String,
    pub entry_index: Option<usize>,
}

impl Row {
    pub fn display_name(&self) -> String {
        if self.is_dir {
            format!("{}\\", self.name)
        } else {
            self.name.clone()
        }
    }

    pub fn size_text(&self) -> String {
        if self.is_dir {
            if self.size == 0 {
                String::new()
            } else {
                format_size(self.size)
            }
        } else {
            format_size(self.size)
        }
    }

    pub fn compressed_text(&self) -> String {
        if self.is_dir {
            String::new()
        } else if self.compressed_size == 0 && self.size > 0 {
            "-".to_string()
        } else {
            format_size(self.compressed_size)
        }
    }
}

pub struct FolderTree {
    pub root: FolderNode,
    stats: HashMap<String, FolderStats>,
}

impl FolderTree {
    pub fn build(entries: &[Entry]) -> Self {
        let mut children: HashMap<String, HashSet<String>> = HashMap::new();
        let mut stats: HashMap<String, FolderStats> = HashMap::new();

        for entry in entries {
            let normalized = normalize(&entry.name);
            if normalized.is_empty() {
                continue;
            }
            let is_dir = entry.is_dir;
            let mut parts = path_parts(&normalized);
            if !is_dir {
                parts.pop();
            }

            let mut parent = String::new();
            for part in parts {
                let path = if parent.is_empty() {
                    part.clone()
                } else {
                    format!("{parent}/{part}")
                };
                children
                    .entry(parent.clone())
                    .or_default()
                    .insert(part.clone());
                parent = path;
            }

            if !is_dir {
                let file_parent = parent_path(&normalized).to_string();
                let mut current = file_parent;
                loop {
                    let stat = stats.entry(current.clone()).or_default();
                    stat.size = stat.size.saturating_add(entry.size);
                    stat.compressed_size =
                        stat.compressed_size.saturating_add(entry.compressed_size);
                    if entry.modified > stat.modified {
                        stat.modified = entry.modified.clone();
                    }
                    if current.is_empty() {
                        break;
                    }
                    current = parent_path(&current).to_string();
                }
            }
        }

        Self {
            root: build_node("", "", &children),
            stats,
        }
    }

    pub fn find(&self, path: &str) -> Option<&FolderNode> {
        if path.is_empty() {
            return Some(&self.root);
        }
        find_node(&self.root, path)
    }

    pub fn folder_count(&self) -> usize {
        count_folders(&self.root).saturating_sub(1)
    }

    pub fn rows(&self, entries: &[Entry], current: &str) -> Vec<Row> {
        let Some(node) = self.find(current) else {
            return Vec::new();
        };

        let mut rows = Vec::new();
        for child in &node.children {
            let stat = self.stats.get(&child.path).cloned().unwrap_or_default();
            rows.push(Row {
                name: child.name.clone(),
                path: child.path.clone(),
                is_dir: true,
                size: stat.size,
                compressed_size: stat.compressed_size,
                modified: stat.modified,
                entry_index: None,
            });
        }

        for (index, entry) in entries.iter().enumerate() {
            if entry.is_dir {
                continue;
            }
            let normalized = normalize(&entry.name);
            if parent_path(&normalized) != current {
                continue;
            }
            let name = normalized
                .rsplit('/')
                .next()
                .unwrap_or(&normalized)
                .to_string();
            rows.push(Row {
                name,
                path: normalized,
                is_dir: false,
                size: entry.size,
                compressed_size: entry.compressed_size,
                modified: entry.modified.clone(),
                entry_index: Some(index),
            });
        }

        rows.sort_by(|left, right| {
            right
                .is_dir
                .cmp(&left.is_dir)
                .then_with(|| natural_cmp(&left.name, &right.name))
        });
        rows
    }

    pub fn entries_under<'a>(&self, entries: &'a [Entry], path: &str) -> Vec<usize> {
        if path.is_empty() {
            return (0..entries.len()).collect();
        }
        let prefix = format!("{}/", path);
        entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                let name = normalize(&entry.name);
                name == path || name.starts_with(&prefix)
            })
            .map(|(index, _)| index)
            .collect()
    }
}

fn find_node<'a>(node: &'a FolderNode, path: &str) -> Option<&'a FolderNode> {
    if node.path == path {
        return Some(node);
    }
    for child in &node.children {
        if let Some(found) = find_node(child, path) {
            return Some(found);
        }
    }
    None
}

fn count_folders(node: &FolderNode) -> usize {
    1 + node.children.iter().map(count_folders).sum::<usize>()
}

fn build_node(name: &str, path: &str, children: &HashMap<String, HashSet<String>>) -> FolderNode {
    let mut child_nodes: Vec<FolderNode> = children
        .get(path)
        .map(|names| {
            names
                .iter()
                .map(|child| {
                    let child_path = if path.is_empty() {
                        child.clone()
                    } else {
                        format!("{path}/{child}")
                    };
                    build_node(child, &child_path, children)
                })
                .collect()
        })
        .unwrap_or_default();
    child_nodes.sort_by(|left, right| natural_cmp(&left.name, &right.name));

    FolderNode {
        name: name.to_string(),
        path: path.to_string(),
        children: child_nodes,
    }
}

pub fn normalize(name: &str) -> String {
    name.replace('\\', "/")
        .split('/')
        .filter(|part| !part.is_empty() && *part != "." && *part != "..")
        .collect::<Vec<_>>()
        .join("/")
}

fn path_parts(path: &str) -> Vec<String> {
    path.split('/')
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn parent_path(path: &str) -> &str {
    path.rsplit_once('/')
        .map(|(parent, _)| parent)
        .unwrap_or("")
}

pub fn ancestors(path: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = String::new();
    for part in path.split('/').filter(|part| !part.is_empty()) {
        if !current.is_empty() {
            current.push('/');
        }
        current.push_str(part);
        result.push(current.clone());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, is_dir: bool) -> Entry {
        Entry {
            name: name.to_string(),
            is_dir,
            size: 1,
            compressed_size: 1,
            modified: String::new(),
            encrypted: false,
        }
    }

    #[test]
    fn builds_tree_and_natural_rows() {
        let entries = vec![
            entry("1.jpg", false),
            entry("10.jpg", false),
            entry("2.jpg", false),
            entry("folder/1.png", false),
            entry("folder/10.png", false),
            entry("folder/2.png", false),
            entry("empty", true),
        ];
        let tree = FolderTree::build(&entries);

        let rows = tree.rows(&entries, "");
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, vec!["empty", "folder", "1.jpg", "2.jpg", "10.jpg"]);

        let rows = tree.rows(&entries, "folder");
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, vec!["1.png", "2.png", "10.png"]);
    }

    #[test]
    fn normalizes_separators() {
        assert_eq!(normalize("사진\\1.jpg"), "사진/1.jpg");
        assert_eq!(normalize("./사진/./1.jpg"), "사진/1.jpg");
        assert_eq!(parent_path("사진/1.jpg"), "사진");
        assert_eq!(ancestors("가/나/다"), vec!["가", "가/나", "가/나/다"]);
    }
}
