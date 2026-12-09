pub mod emit;
pub mod error;
pub mod git;
pub mod rg;
pub mod tools;
pub mod ts;
pub mod utils;

pub use error::{Error, Result};
pub use git::Commit;
pub use rg::RgMatch;
pub use ts::TsSymbol;
pub use utils::{
    branch_count, branch_re, extract_name, find_end_brace, find_end_indent, normalized_path,
    symbol_kind, Lang, SYMBOL_PATTERN,
};
