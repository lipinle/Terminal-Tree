//! Bounded, read-only tree navigation. Never use rows as write authorization.
use crate::{scan_bounded, Entry, Order};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const MAX_SCAN: usize = 4096;
const MAX_ROWS: usize = 16384;
const MAX_EXPANDED: usize = 64;
pub const MAX_DEPTH: usize = 16;

#[derive(Debug)]
pub struct TreeRow {
    pub entry: Entry,
    pub depth: usize,
    pub expanded: bool,
    branch_mask: u32,
}

/// The last cell is an expansion indicator only for a real directory.
pub fn branch_end(entry: &Entry, last: bool, expanded: bool) -> &'static str {
    match (last, entry.directory && !entry.symlink, expanded) {
        (true, true, true) => "└─▾",
        (true, true, false) => "└─▸",
        (false, true, true) => "├─▾",
        (false, true, false) => "├─▸",
        (true, false, _) => "└──",
        (false, false, _) => "├──",
    }
}

impl TreeRow {
    /// The branch prefix uses one-cell glyphs. Compact deep indentation
    /// retains the final connector, leaving space for the entry name.
    pub fn branch_prefix(&self, columns: usize) -> String {
        let ancestors = self.depth - 1;
        if columns < 4 {
            return branch_end(
                &self.entry,
                self.branch_mask & (1 << ancestors) == 0,
                self.expanded,
            )
            .chars()
            .take(columns)
            .collect();
        }
        let keep = (columns.saturating_sub(4) / 4).min(ancestors);
        let keep = if keep < ancestors {
            (columns.saturating_sub(6) / 4).min(ancestors)
        } else {
            keep
        };
        let mut prefix = String::new();
        if keep < ancestors && columns >= 6 {
            prefix.push_str("… ");
        }
        for level in ancestors - keep..ancestors {
            prefix.push_str(if self.branch_mask & (1 << level) != 0 {
                "│   "
            } else {
                "    "
            });
        }
        let last = self.branch_mask & (1 << ancestors) == 0;
        prefix.push_str(branch_end(&self.entry, last, self.expanded));
        prefix.push(' ');
        prefix
    }
}

#[derive(Debug)]
pub struct TreeModel {
    root: PathBuf,
    #[cfg(unix)]
    root_identity: (u64, u64),
    rows: Vec<TreeRow>,
    selected: usize,
    top: usize,
    depth_limit: usize,
    hidden: bool,
    order: Order,
}

fn plain_directory(path: &Path) -> io::Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(io::Error::other(
            "tree expansion requires a plain directory",
        ));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & REPARSE_POINT != 0 {
            return Err(io::Error::other("tree expansion refuses reparse points"));
        }
    }
    Ok(metadata)
}

impl TreeModel {
    pub fn new(root: &Path, hidden: bool, order: Order) -> io::Result<Self> {
        let root = root.canonicalize()?;
        let metadata = plain_directory(&root)?;
        #[cfg(unix)]
        let root_identity = {
            use std::os::unix::fs::MetadataExt;
            (metadata.dev(), metadata.ino())
        };
        #[cfg(not(unix))]
        let _ = metadata;
        let rows = scan_bounded(&root, hidden, order, "", MAX_SCAN)?
            .into_iter()
            .map(|entry| TreeRow {
                entry,
                depth: 1,
                expanded: false,
                branch_mask: 0,
            })
            .collect();
        let mut model = Self {
            root,
            #[cfg(unix)]
            root_identity,
            rows,
            selected: 0,
            top: 0,
            depth_limit: 4,
            hidden,
            order,
        };
        model.check_directory(&model.root)?;
        model.rebuild_branches();
        Ok(model)
    }

    // Derive continuation bits only when the hierarchy changes. A reverse
    // pass finds following siblings; a forward pass inherits ancestor bits.
    fn rebuild_branches(&mut self) {
        let mut following = 0u32;
        for row in self.rows.iter_mut().rev() {
            let bit = 1u32 << (row.depth - 1);
            row.branch_mask = following & bit;
            following = (following & (bit - 1)) | bit;
        }
        let mut ancestors = 0u32;
        for row in &mut self.rows {
            let bit = 1u32 << (row.depth - 1);
            row.branch_mask |= ancestors & (bit - 1);
            ancestors = row.branch_mask;
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn rows(&self) -> &[TreeRow] {
        &self.rows
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn depth_limit(&self) -> usize {
        self.depth_limit
    }

    pub fn select(&mut self, index: usize) {
        self.selected = index.min(self.rows.len().saturating_sub(1));
    }

    pub fn shift(&mut self, delta: isize) {
        self.select(self.selected.saturating_add_signed(delta));
    }

    pub fn viewport(&mut self, height: usize) -> (usize, usize) {
        let height = height.max(1);
        self.top = self.top.min(self.rows.len().saturating_sub(height));
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected.saturating_sub(self.top) >= height {
            self.top = self.selected + 1 - height;
        }
        (
            self.top,
            self.top.saturating_add(height).min(self.rows.len()),
        )
    }

    // Recheck each observed descendant component, not only the final component.
    // This is best-effort for a read-only view, not race-free authorization.
    fn check_directory(&self, path: &Path) -> io::Result<()> {
        let root_metadata = plain_directory(&self.root)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if (root_metadata.dev(), root_metadata.ino()) != self.root_identity {
                return Err(io::Error::other("tree root identity changed"));
            }
        }
        if self.root.canonicalize()? != self.root {
            return Err(io::Error::other("tree root changed"));
        }
        let relative = path
            .strip_prefix(&self.root)
            .map_err(|_| io::Error::other("tree path outside root"))?;
        let mut current = self.root.clone();
        for part in relative.components() {
            if !matches!(part, std::path::Component::Normal(_)) {
                return Err(io::Error::other("invalid tree component"));
            }
            current.push(part);
            let metadata = plain_directory(&current)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if metadata.dev() != root_metadata.dev() {
                    return Err(io::Error::other("tree expansion refuses device changes"));
                }
            }
            #[cfg(not(unix))]
            let _ = (&root_metadata, &metadata);
        }
        Ok(())
    }

    pub fn expand(&mut self) -> io::Result<()> {
        self.expand_bounded(MAX_SCAN)
    }

    /// Eagerly show one level of children, within a separate initial budget.
    /// Unreadable, oversized and cross-device folders remain collapsed.
    pub fn expand_first_layer(&mut self) {
        const AUTO_CHILDREN: usize = 2048;
        const AUTO_PER_FOLDER: usize = 512;
        let selected = self
            .rows
            .get(self.selected)
            .map(|r| r.entry.path.clone());
        let initial = self.rows.len();
        let mut index = 0;
        let mut attempts = 0;
        while index < self.rows.len() && attempts < MAX_EXPANDED {
            let row = &self.rows[index];
            if row.depth == 1 && row.entry.directory && !row.entry.symlink && !row.expanded {
                let remaining = AUTO_CHILDREN.saturating_sub(self.rows.len().saturating_sub(initial));
                if remaining == 0 {
                    break;
                }
                attempts += 1;
                self.select(index);
                let _ = self.expand_bounded(remaining.min(AUTO_PER_FOLDER));
            }
            index += 1;
        }
        if let Some(path) = selected {
            if let Some(index) = self.rows.iter().position(|r| r.entry.path == path) {
                self.select(index);
            }
        }
    }

    fn expand_bounded(&mut self, limit: usize) -> io::Result<()> {
        let Some(row) = self.rows.get(self.selected) else {
            return Ok(());
        };
        if row.expanded || !row.entry.directory {
            return Ok(());
        }
        if row.entry.symlink {
            return Err(io::Error::other("tree expansion refuses symlinks"));
        }
        if row.depth >= self.depth_limit {
            return Err(io::Error::other("tree depth limit reached"));
        }
        if self.rows.iter().filter(|row| row.expanded).count() >= MAX_EXPANDED {
            return Err(io::Error::other("expanded directory limit reached"));
        }
        let path = row.entry.path.clone();
        let depth = row.depth + 1;
        let budget = limit.min(MAX_ROWS.saturating_sub(self.rows.len()));
        self.check_directory(&path)?;
        let children = scan_bounded(&path, self.hidden, self.order, "", budget)?;
        self.check_directory(&path)?;
        // Commit only after the entire bounded scan succeeds.
        let children = children.into_iter().map(|entry| TreeRow {
            entry,
            depth,
            expanded: false,
            branch_mask: 0,
        });
        drop(
            self.rows
                .splice(self.selected + 1..self.selected + 1, children),
        );
        self.rows[self.selected].expanded = true;
        self.rebuild_branches();
        Ok(())
    }

    pub fn collapse_or_parent(&mut self) {
        let Some(row) = self.rows.get(self.selected) else {
            return;
        };
        let depth = row.depth;
        if row.expanded {
            let start = self.selected + 1;
            let end = start
                + self.rows[start..]
                    .iter()
                    .take_while(|child| child.depth > depth)
                    .count();
            drop(self.rows.drain(start..end));
            self.rows[self.selected].expanded = false;
            self.rebuild_branches();
        } else if depth > 1 {
            if let Some(parent) = self.rows[..self.selected]
                .iter()
                .rposition(|candidate| candidate.depth == depth - 1)
            {
                self.selected = parent;
            }
        }
        self.top = self.top.min(self.selected);
    }

    pub fn set_depth_limit(&mut self, limit: usize) -> io::Result<()> {
        if !(1..=MAX_DEPTH).contains(&limit) {
            return Err(io::Error::other("invalid tree depth limit"));
        }
        while self
            .rows
            .get(self.selected)
            .is_some_and(|row| row.depth > limit)
        {
            // Move to an ancestor even when the selected row is expanded.
            let depth = self.rows[self.selected].depth;
            let parent = self.rows[..self.selected]
                .iter()
                .rposition(|row| row.depth == depth - 1)
                .ok_or_else(|| io::Error::other("invalid tree structure"))?;
            self.selected = parent;
        }
        let selected_path = self
            .rows
            .get(self.selected)
            .map(|row| row.entry.path.clone());
        self.rows.retain(|row| row.depth <= limit);
        for row in &mut self.rows {
            if row.depth == limit {
                row.expanded = false;
            }
        }
        self.selected = selected_path
            .and_then(|path| self.rows.iter().position(|row| row.entry.path == path))
            .unwrap_or(0);
        self.top = self.top.min(self.selected);
        self.depth_limit = limit;
        self.rebuild_branches();
        Ok(())
    }

    pub fn refresh(&mut self) -> io::Result<()> {
        // Discard cached descendants only after a fresh root scan succeeds.
        // Keep the original canonical root, rather than accepting a new link target.
        self.check_directory(&self.root)?;
        let entries = scan_bounded(&self.root, self.hidden, self.order, "", MAX_SCAN)?;
        self.check_directory(&self.root)?;
        self.rows = entries
            .into_iter()
            .map(|entry| TreeRow {
                entry,
                depth: 1,
                expanded: false,
                branch_mask: 0,
            })
            .collect();
        self.selected = 0;
        self.top = 0;
        self.rebuild_branches();
        Ok(())
    }
}
