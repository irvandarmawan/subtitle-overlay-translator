//! Demo end-to-end OCR: load image → run RapidOCR → print text.
//!
//! ## Usage
//!
//! ```sh
//! cargo run --example ocr_demo --features rapid-ocr -- <image_path> [model_dir]
//! ```
//!
//! Default `model_dir` = `models`. Pastikan direktori tersebut berisi:
//!
//! | File | Deskripsi |
//! |------|-----------|
//! | `libonnxruntime.so` | ONNX Runtime shared library |
//! | `rec/ch_PP-OCRv4_rec.onnx` | Model rekognisi PP-OCRv4 |
//! | `rec/ppocr_keys_v1.txt` | Kamus karakter (6623 entri) |

use core_engine::{OcrEngine, RapidOcrEngine};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: {} <image_path> [model_dir]", args[0]);
        eprintln!();
        eprintln!("Default model_dir: models");
        std::process::exit(1);
    }

    let image_path = &args[1];
    let model_dir = args.get(2).map(|s| s.as_str()).unwrap_or("models");

    // --- Load image ---
    let img = image::open(image_path).unwrap_or_else(|e| {
        eprintln!("Error loading image `{image_path}': {e}");
        std::process::exit(1);
    });

    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    let pixels = rgba.into_raw();

    // Crop bottom 15% of the frame (subtitle region), matching the Android
    // ScreenCaptureService behaviour. For small images (<200px tall) the
    // entire frame is used as-is.
    let crop_ratio = 0.15f32;
    let crop_height = if height > 200 {
        (height as f32 * crop_ratio).round() as u32
    } else {
        height
    };
    let crop_start = height - crop_height;
    let row_bytes = (width * 4) as usize;
    let cropped: Vec<u8> = (crop_start..height)
        .flat_map(|y| {
            let off = (y * width * 4) as usize;
            pixels[off..off + row_bytes].iter().copied()
        })
        .collect();

    println!(
        "Image : {image_path}  ({width}x{height}, crop bottom {crop_height}px = {:.0}%)",
        crop_ratio * 100.0
    );
    println!("Models: {model_dir}");
    println!();

    // --- Init OCR engine ---
    print!("Loading RapidOcrEngine ... ");
    let _ = std::io::Write::flush(&mut std::io::stdout());
    let t0 = std::time::Instant::now();
    let mut engine = RapidOcrEngine::new(model_dir).unwrap_or_else(|e| {
        eprintln!("FAIL");
        eprintln!("Error: {e}");
        std::process::exit(1);
    });
    println!("OK ({:.0}ms)", t0.elapsed().as_secs_f64() * 1000.0);

    // --- Run OCR ---
    print!("Running OCR ... ");
    let _ = std::io::Write::flush(&mut std::io::stdout());
    let t1 = std::time::Instant::now();
    let result = engine
        .recognize(&cropped, width, crop_height)
        .unwrap_or_else(|e| {
            eprintln!("FAIL");
            eprintln!("OCR error: {e}");
            std::process::exit(1);
        });
    println!("OK ({:.1}ms)", t1.elapsed().as_secs_f64() * 1000.0);

    println!();
    println!("=========================");
    println!(" Text       : \"{}\"", result.text);
    println!(" Confidence : {:.4}", result.confidence);
    println!(" Total time : {:.1}ms", t0.elapsed().as_secs_f64() * 1000.0);
    println!("=========================");
}
