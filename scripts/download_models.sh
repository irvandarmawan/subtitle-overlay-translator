#!/usr/bin/env bash
# Download model PP-OCRv4 + dictionary + ONNX Runtime untuk testing demo OCR.
#
# Usage:  ./scripts/download_models.sh [target_dir]
# Default target_dir: models
#
# Hasil:
#   <target_dir>/libonnxruntime.so          (ONNX Runtime 1.19.2, ~16MB)
#   <target_dir>/rec/ch_PP-OCRv4_rec.onnx   (PP-OCRv4 rec model, ~11MB)
#   <target_dir>/rec/ppocr_keys_v1.txt      (kamus karakter, 6623 entri)
set -euo pipefail

DIR="${1:-models}"
mkdir -p "$DIR/rec"

echo "==> Dictionary (ppocr_keys_v1.txt)"
curl -fsSL -o "$DIR/rec/ppocr_keys_v1.txt" \
  "https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/main/ppocr/utils/ppocr_keys_v1.txt"

echo "==> PP-OCRv4 recognition model (ch_PP-OCRv4_rec.onnx)"
curl -fsSL -o "$DIR/rec/ch_PP-OCRv4_rec.onnx" \
  "https://huggingface.co/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_rec_infer.onnx"

echo "==> ONNX Runtime shared library (libonnxruntime.so)"
# Ekstrak dari NuGet package Microsoft.ML.OnnxRuntime (multi-platform).
# Package berisi .so untuk linux-x64 dan linux-arm64.
TMP="$(mktemp -d)"
curl -fsSL -o "$TMP/ort.nupkg" \
  "https://www.nuget.org/api/v2/package/Microsoft.ML.OnnxRuntime/1.19.2"
python3 -c "
import zipfile, sys, os
z = zipfile.ZipFile('$TMP/ort.nupkg')
target = os.environ.get('ORT_ARCH', 'linux-x64')
for n in z.namelist():
    if n.endswith('libonnxruntime.so') and f'runtimes/{target}/' in n:
        z.extract(n, '$TMP')
        os.replace(os.path.join('$TMP', n), '$DIR/libonnxruntime.so')
        print(f'Extracted {target}: {n}')
        sys.exit(0)
print('ERROR: no .so found for ' + target, file=sys.stderr)
sys.exit(1)
"
rm -rf "$TMP"

echo ""
echo "Done. File di $DIR/:"
ls -lh "$DIR"/libonnxruntime.so "$DIR"/rec/ch_PP-OCRv4_rec.onnx "$DIR"/rec/ppocr_keys_v1.txt
echo ""
echo "Test demo:"
echo "  cargo run --example ocr_demo --features rapid-ocr -- <image.png> $DIR"
