use core_engine::translate::{CTranslate2Translator, TranslatorEngine};
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Path to the CTranslate2 model directory (quickmt en-id)
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set");
    let model_dir = PathBuf::from(manifest_dir)
        .join("../../models/translate/quickmt-en-id")
        .canonicalize()
        .expect("canonicalize model dir");
    // Initialize translator
    let mut translator = CTranslate2Translator::new(&model_dir)?;
    // Translate a sample English sentence to Indonesian
    let src = "Hello world! This is a test of the subtitle overlay translator.";
    let result = translator.translate(src, "en", "id")?;
    println!("Source: {}", src);
    println!("Translated: {}", result);
    Ok(())
}
