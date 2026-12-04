import os
from huggingface_hub import snapshot_download

dest = '/home/van/workspace/subtitle-overlay-translator/models/translate/quickmt-en-id'
os.makedirs(dest, exist_ok=True)
path = snapshot_download('quickmt/quickmt-en-id', local_dir=dest, cache_dir=os.path.expanduser('~/.cache/huggingface'))
print('Downloaded to', path)
