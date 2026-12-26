//! # xray-vfs
//!
//! High-performance pure Rust Virtual File System (VFS) and archive decompressor
//! for the X-Ray Monolith Engine (`.db` and `.xdb` formats).
//! Supports native Win32 memory-mapped zero-copy archives, Chunk 666 header resolution,
//! priority `gamedata/` -> `.xdb*` -> `.db*` layering, `$game_*$` path aliases,
//! bounds-checked LZO1X + LZHuf decompression, and parallel multi-threaded extraction.

pub mod archive;
pub mod lzhuf;
pub mod lzo;
pub mod mmap;
pub mod mod_manager;
pub mod pack;
pub mod vfs;

pub use archive::{
    ArchiveBacking, ArchiveEntry, ArchiveHeader, CFS_COMPRESS_MARK, CFS_HEADER_CHUNK_ID,
    MountedArchive, VfsError, XRayArchive, compute_crc32,
};
pub use lzhuf::{LzhufError, compress_lzhuf, decompress_lzhuf, decompress_lzhuf_with_limit};
pub use lzo::{LzoError, compress_lzo1x, decompress_lzo1x};
pub use mmap::MappedFile;
pub use mod_manager::{
    CompatRow, CompatStatus, ModCategory, ModEntry, ModManager, anomaly_default_mod_matrix,
    mount_game_with_mods,
};
pub use vfs::{VfsSource, VirtualFileSystem, normalize_virtual_path, normalize_virtual_prefix};
