//! Reading and writing of bitcode.

mod read;
mod write;

pub use read::{read, read_lazy};
#[cfg(unix)]
pub use write::write_fd;
pub use write::{write, write_file};
