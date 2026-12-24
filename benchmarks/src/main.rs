use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::Instant;
use xray_core::LtxDocument;

#[derive(Debug, Deserialize)]
struct FixtureEntry {
    rel_path: String,
    size_bytes: u64,
    sha256: String,
    format: String,
}

#[derive(Debug, Deserialize)]
struct FixtureManifest {
    total_fixtures: usize,
    fixtures: Vec<FixtureEntry>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("=== X-Ray Anomaly Benchmark: xray-core Production LTX Parser ===");

    let base_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("benchmark package has no workspace parent")?
        .canonicalize()?;
    let manifest_path = base_dir.join("docs").join("benchmarks").join("fixtures_manifest.json");
    let manifest_content = fs::read_to_string(&manifest_path)?;
    let manifest: FixtureManifest = serde_json::from_str(&manifest_content)?;
    if manifest.total_fixtures != manifest.fixtures.len() {
        return Err(format!(
            "fixture manifest count mismatch: declares {}, contains {}",
            manifest.total_fixtures,
            manifest.fixtures.len()
        ).into());
    }

    let mut ltx_fixtures: Vec<(String, String)> = Vec::new();
    let mut total_ltx_bytes: usize = 0;

    for entry in &manifest.fixtures {
        if entry.format == "ltx" {
            let full_path = base_dir.join(&entry.rel_path).canonicalize()?;
            if !full_path.starts_with(&base_dir) {
                return Err(format!("fixture path escapes repository root: {}", entry.rel_path).into());
            }
            let bytes = fs::read(&full_path)?;
            if bytes.len() as u64 != entry.size_bytes {
                return Err(format!("fixture size mismatch: {}", entry.rel_path).into());
            }
            let digest = Sha256::digest(&bytes);
            let actual_sha256 = format!("{digest:x}");
            if !actual_sha256.eq_ignore_ascii_case(&entry.sha256) {
                return Err(format!("fixture SHA-256 mismatch: {}", entry.rel_path).into());
            }
            let text = String::from_utf8(bytes)?;
            total_ltx_bytes = total_ltx_bytes
                .checked_add(text.len())
                .ok_or("total LTX fixture size overflow")?;
            ltx_fixtures.push((entry.rel_path.clone(), text));
        }
    }

    if ltx_fixtures.is_empty() || total_ltx_bytes == 0 {
        return Err("fixture manifest contains no non-empty LTX fixtures".into());
    }

    println!("Loaded {} LTX fixtures (total {} bytes text)", ltx_fixtures.len(), total_ltx_bytes);

    // Parse every fixture whose size and SHA-256 match the manifest.
    println!("\n--- Parsing {} verified LTX fixtures ---", ltx_fixtures.len());
    let mut fixture_sections_count = 0;
    let mut fixture_entries_count = 0;
    for (_path, text) in &ltx_fixtures {
        let doc = LtxDocument::parse(text);
        fixture_sections_count += doc.sections.len();
        for sec in doc.sections.values() {
            fixture_entries_count += sec.entries.len();
        }
    }
    println!("Parsed {} verified fixtures; the parser API reports structure but no per-file error status.", ltx_fixtures.len());
    println!("Total sections cataloged: {}, total key-value entries: {}", fixture_sections_count, fixture_entries_count);

    // Warm-up pass
    for (_, text) in &ltx_fixtures {
        let doc = LtxDocument::parse(text);
        black_box(doc.sections.len());
    }

    // 5 repeated measurement runs (1,000 passes across all verified LTX fixtures)
    let iterations = 1000;
    println!("\nExecuting 5 parser benchmark runs ({} iterations each across {} LTX files)...", iterations, ltx_fixtures.len());

    let mut throughputs: Vec<f64> = Vec::new();

    for run in 1..=5 {
        let start = Instant::now();
        let mut total_sections = 0;
        let mut total_keys = 0;

        for _ in 0..iterations {
            for (_, text) in &ltx_fixtures {
                let doc = LtxDocument::parse(text);
                total_sections += doc.sections.len();
                for sec in doc.sections.values() {
                    total_keys += sec.entries.len();
                }
            }
        }

        black_box(total_sections);
        black_box(total_keys);
        let elapsed = start.elapsed();

        let total_mb = ((total_ltx_bytes * iterations) as f64) / (1024.0 * 1024.0);
        let throughput_mb_s = total_mb / elapsed.as_secs_f64();
        throughputs.push(throughput_mb_s);

        println!("  Run {}: {:?} ({:.2} MB/s throughput, {} sections, {} keys parsed)",
            run, elapsed, throughput_mb_s, total_sections, total_keys);
    }

    let mean_throughput: f64 = throughputs.iter().sum::<f64>() / throughputs.len() as f64;
    println!("\n>>> Mean Throughput: {:.2} MB/s ({:.2} MiB/s) <<<", mean_throughput, mean_throughput * (1_000_000.0 / (1024.0 * 1024.0)));

    Ok(())
}
