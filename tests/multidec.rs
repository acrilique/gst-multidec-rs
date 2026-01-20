use gst::prelude::*;
use std::io::Write;

fn init() {
    use std::sync::Once;
    static INIT: Once = Once::new();

    INIT.call_once(|| {
        gst::init().unwrap();
        gst::Plugin::load_file(std::path::Path::new("target/debug/librsmultidec.so"))
            .expect("Failed to load multidec plugin");
    });
}

/// Creates random data of the specified size in bytes
fn create_random_data(size: usize) -> Vec<u8> {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};

    let mut data = Vec::with_capacity(size);
    let state = RandomState::new();

    // Generate pseudo-random data using the hasher
    let mut i: u64 = 0;
    while data.len() < size {
        let mut hasher = state.build_hasher();
        hasher.write_u64(i);
        let hash_bytes = hasher.finish().to_le_bytes();
        for &byte in &hash_bytes {
            if data.len() < size {
                data.push(byte);
            }
        }
        i += 1;
    }
    data
}

fn run_decompression_test<F>(data_size: usize, extension: &str, compress_fn: F)
where
    F: FnOnce(&[u8]) -> Vec<u8>,
{
    init();

    let tmpdir = tempfile::tempdir().expect("Failed to create temp directory");
    let tmpdir_path = tmpdir.path();

    let original_data = create_random_data(data_size);
    let compressed_data = compress_fn(&original_data);

    let compressed_file_path = tmpdir_path.join(format!("file.txt.{}", extension));
    {
        let mut file =
            std::fs::File::create(&compressed_file_path).expect("Failed to create compressed file");
        file.write_all(&compressed_data)
            .expect("Failed to write compressed data");
    }

    let output_file_path = tmpdir_path.join("file.txt.gst");

    let pipeline_str = format!(
        "filesrc location={} ! rsmultidec ! filesink location={}",
        compressed_file_path.display(),
        output_file_path.display()
    );

    let pipeline = gst::parse::launch(&pipeline_str)
        .expect("Failed to create pipeline")
        .downcast::<gst::Pipeline>()
        .expect("Failed to downcast to Pipeline");

    pipeline
        .set_state(gst::State::Playing)
        .expect("Failed to set pipeline to Playing");

    let bus = pipeline.bus().unwrap();
    let mut eos = false;

    while let Some(msg) = bus.timed_pop(gst::ClockTime::from_seconds(30)) {
        use gst::MessageView;
        match msg.view() {
            MessageView::Eos(..) => {
                eos = true;
                break;
            }
            MessageView::Error(err) => {
                panic!("Pipeline error: {} (debug: {:?})", err.error(), err.debug());
            }
            _ => (),
        }
    }

    pipeline
        .set_state(gst::State::Null)
        .expect("Failed to set pipeline to Null");

    assert!(eos, "Pipeline did not reach EOS");

    let decompressed_data =
        std::fs::read(&output_file_path).expect("Failed to read decompressed file");

    assert_eq!(
        original_data.len(),
        decompressed_data.len(),
        "Decompressed file size mismatch: expected {}, got {}",
        original_data.len(),
        decompressed_data.len()
    );

    assert_eq!(
        original_data, decompressed_data,
        "Decompressed data does not match original data"
    );
}

fn run_caps_test<F>(data_size: usize, caps_str: &str, compress_fn: F)
where
    F: FnOnce(&[u8]) -> Vec<u8>,
{
    init();

    let tmpdir = tempfile::tempdir().expect("Failed to create temp directory");
    let tmpdir_path = tmpdir.path();

    let original_data = create_random_data(data_size);
    let compressed_data = compress_fn(&original_data);

    let compressed_file_path = tmpdir_path.join("file.bin");
    {
        let mut file =
            std::fs::File::create(&compressed_file_path).expect("Failed to create compressed file");
        file.write_all(&compressed_data)
            .expect("Failed to write compressed data");
    }

    let output_file_path = tmpdir_path.join("file.out");

    let pipeline_str = format!(
        "filesrc location={} ! capsfilter caps={} ! rsmultidec ! filesink location={}",
        compressed_file_path.display(),
        caps_str,
        output_file_path.display()
    );

    let pipeline = gst::parse::launch(&pipeline_str)
        .expect("Failed to create pipeline")
        .downcast::<gst::Pipeline>()
        .expect("Failed to downcast to Pipeline");

    pipeline
        .set_state(gst::State::Playing)
        .expect("Failed to set pipeline to Playing");

    let bus = pipeline.bus().unwrap();
    let mut eos = false;

    while let Some(msg) = bus.timed_pop(gst::ClockTime::from_seconds(30)) {
        use gst::MessageView;
        match msg.view() {
            MessageView::Eos(..) => {
                eos = true;
                break;
            }
            MessageView::Error(err) => {
                panic!("Pipeline error: {} (debug: {:?})", err.error(), err.debug());
            }
            _ => (),
        }
    }

    pipeline
        .set_state(gst::State::Null)
        .expect("Failed to set pipeline to Null");

    assert!(eos, "Pipeline did not reach EOS");

    let decompressed_data =
        std::fs::read(&output_file_path).expect("Failed to read decompressed file");

    assert_eq!(
        original_data.len(),
        decompressed_data.len(),
        "Decompressed file size mismatch: expected {}, got {}",
        original_data.len(),
        decompressed_data.len()
    );

    assert_eq!(
        original_data, decompressed_data,
        "Decompressed data does not match original data"
    );
}

// ============== COMPRESSION HELPERS ==============

fn compress_zstd(data: &[u8]) -> Vec<u8> {
    zstd::encode_all(data, 3).expect("Failed to compress data with zstd")
}

fn compress_gzip(data: &[u8]) -> Vec<u8> {
    use flate2::Compression;
    use flate2::write::GzEncoder;

    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(data)
        .expect("Failed to write data to gzip encoder");
    encoder.finish().expect("Failed to finish gzip compression")
}

fn compress_bzip2(data: &[u8]) -> Vec<u8> {
    use bzip2::Compression;
    use bzip2::write::BzEncoder;

    let mut encoder = BzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(data)
        .expect("Failed to write data to bzip2 encoder");
    encoder
        .finish()
        .expect("Failed to finish bzip2 compression")
}

// ============== ZSTD TESTS ==============

#[test]
fn test_zstd_decompression_small() {
    run_decompression_test(1024, "zst", compress_zstd);
}

#[test]
fn test_zstd_decompression_medium() {
    run_decompression_test(100 * 1024, "zst", compress_zstd);
}

#[test]
fn test_zstd_decompression_large() {
    run_decompression_test(1024 * 1024, "zst", compress_zstd);
}

#[test]
fn test_zstd_decompression_10mb() {
    run_decompression_test(10 * 1024 * 1024, "zst", compress_zstd);
}

// ============== GZIP TESTS ==============

#[test]
fn test_gzip_decompression_small() {
    run_decompression_test(1024, "gz", compress_gzip);
}

#[test]
fn test_gzip_decompression_medium() {
    run_decompression_test(100 * 1024, "gz", compress_gzip);
}

#[test]
fn test_gzip_decompression_large() {
    run_decompression_test(1024 * 1024, "gz", compress_gzip);
}

#[test]
fn test_gzip_decompression_10mb() {
    run_decompression_test(10 * 1024 * 1024, "gz", compress_gzip);
}

// ============== BZIP2 TESTS ==============

#[test]
fn test_bzip2_decompression_small() {
    run_decompression_test(1024, "bz2", compress_bzip2);
}

#[test]
fn test_bzip2_decompression_medium() {
    run_decompression_test(100 * 1024, "bz2", compress_bzip2);
}

#[test]
fn test_bzip2_decompression_large() {
    run_decompression_test(1024 * 1024, "bz2", compress_bzip2);
}

#[test]
fn test_bzip2_decompression_10mb() {
    run_decompression_test(10 * 1024 * 1024, "bz2", compress_bzip2);
}

// ============== CAPS TESTS ==============

#[test]
fn test_caps_zstd() {
    run_caps_test(10 * 1024, "application/x-zstd", compress_zstd);
}

#[test]
fn test_caps_gzip() {
    run_caps_test(10 * 1024, "application/x-gzip", compress_gzip);
}

#[test]
fn test_caps_bzip() {
    run_caps_test(10 * 1024, "application/x-bzip", compress_bzip2);
}

#[test]
fn test_unsupported_caps_fails() {
    init();

    let tmpdir = tempfile::tempdir().expect("Failed to create temp directory");
    let tmpdir_path = tmpdir.path();

    // Create some arbitrary data (not compressed)
    let data = create_random_data(1024);
    let input_file_path = tmpdir_path.join("file.bin");
    {
        let mut file =
            std::fs::File::create(&input_file_path).expect("Failed to create input file");
        file.write_all(&data).expect("Failed to write data");
    }

    let output_file_path = tmpdir_path.join("file.out");

    let pipeline_str = format!(
        "filesrc location={} ! capsfilter caps=application/x-unsupported ! rsmultidec ! filesink location={}",
        input_file_path.display(),
        output_file_path.display()
    );

    let result = gst::parse::launch(&pipeline_str);

    assert!(
        result.is_err(),
        "Pipeline creation should fail with unsupported caps, but it succeeded"
    );
}
