use std::fs::{self, File};
use std::io::{BufWriter, Error, ErrorKind, Write};
use std::path::Path;

use xray_vfs::MountedArchive;
use xray_vfs::pack::{Packing, write_pack};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [mode, source, destination] = args.as_slice() else {
        return Err(Error::other(
            "usage: xray-pack <zstd|lzma2|textures> <source.db0> <destination.db0>",
        )
        .into());
    };
    let packing = match mode.to_str() {
        Some("zstd") => Packing::Zstd,
        Some("lzma2") => Packing::Lzma2,
        Some("textures") => Packing::Textures,
        _ => return Err(Error::other("expected zstd, lzma2, or textures").into()),
    };

    let input = MountedArchive::open_mmap(source)?;
    let destination = Path::new(destination);
    if destination.exists() {
        return Err(Error::new(ErrorKind::AlreadyExists, "destination already exists").into());
    }
    let mut temporary = destination.as_os_str().to_os_string();
    temporary.push(".partial");
    let temporary = Path::new(&temporary);
    let file = File::create_new(temporary)?;
    let result = (|| {
        let mut output = BufWriter::new(file);
        write_pack(&input, &mut output, packing)?;
        output.flush()?;
        output.get_ref().sync_all()?;
        drop(output);

        let packed = MountedArchive::open_mmap(temporary)?;
        if packed.archive.header != input.archive.header
            || input.archive.entries.len() != packed.archive.entries.len()
            || input.archive.entries.iter().any(|(key, entry)| {
                !packed.archive.entries.get(key).is_some_and(|restored| {
                    restored.uncompressed_size == entry.uncompressed_size
                        && restored.crc == entry.crc
                })
            })
        {
            return Err(Error::other("packed archive index differs from the source").into());
        }
        drop(packed);
        // Publish without replacing a destination created by another process
        // after the initial existence check (rename would overwrite on Unix).
        fs::hard_link(temporary, destination)?;
        fs::remove_file(temporary)?;
        let size = fs::metadata(destination)?.len();
        println!(
            "{}: {} -> {} bytes",
            destination.display(),
            input.backing.as_slice().len(),
            size
        );
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}
