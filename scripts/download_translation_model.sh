#!/usr/bin/env bash
# Download OPUS-MT EN->ID model for CTranslate2 (ctranslate2) + vocab files.
# Target dir default: models/translate (relative to repo root).
# Files: model.bin, source.spm, target.spm, shared_vocabulary.json, vocab.json, tokenizer_config.json, config.json
# Total ~78 MB.

set -euo pipefail

DIR="${1:-models/translate}"
mkdir -p "$DIR"

BASE="https://huggingface.co/manancode/opus-mt-en-id-ctranslate2-android/resolve/main"
FILES=(
    model.bin
    source.spm
    target.spm
    shared_vocabulary.json
    vocab.json
    tokenizer_config.json
    config.json
)

for f in "${FILES[@]}"; do
    echo "Downloading $f..."
    curl -fsSL -o "$DIR/$f" "$BASE/$f"
done

echo "All files downloaded to $DIR."
