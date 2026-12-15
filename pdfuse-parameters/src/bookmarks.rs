use clap::ValueEnum;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, ValueEnum, Serialize, Deserialize, PartialEq, Eq)]
#[derive(Default)]
pub enum Bookmarks{
    /// No per-file bookmark is generated. Bookmarks already present in the
    /// input documents are still preserved.
    None,
    /// No bookmark is generated and all bookmarks (outlines) present in the
    /// input documents are removed.
    Strip,
    /// A per-file bookmark containing only the index is generated.
    Index,
    /// A per-file bookmark containing only the filename is generated.
    Name,
    /// A per-file bookmark containing the index and filename is generated.
    #[default]
    IndexName,
}

impl std::fmt::Display for Bookmarks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = self.to_possible_value().expect("No variant is skipped");
        f.write_str(value.get_name())
    }
}