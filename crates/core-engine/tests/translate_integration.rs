#[cfg(all(test, feature = "local-translate"))]
mod integration {
    use core_engine::CTranslate2Translator;
    use core_engine::TranslatorEngine;
    use std::path::Path;

    #[test]
    fn test_translation_en_id() {
        // Ensure model files exist; if not, skip test.
        let model_dir = Path::new("models/translate");
        if !model_dir.join("model.bin").exists() {
            eprintln!("Translation model not found; run scripts/download_translation_model.sh first.");
            return;
        }
        let mut translator = CTranslate2Translator::new(model_dir).expect("init translator");
        let src = "Hello world!";
        let res = translator.translate(src, "en", "id").expect("translate");
        assert!(!res.is_empty(), "translation should not be empty");
        // Indonesian translation of "Hello world!" is typically "Halo dunia!" – allow variations.
        assert!(res.to_lowercase().contains("halo"), "expected Indonesian output");
    }
}
