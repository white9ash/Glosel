"""固定公开样例的英译中对照。依赖与模型仅放在 target/p031，不联网。"""

import argparse
import csv
import hashlib
from pathlib import Path
import sys
from time import perf_counter_ns
from zipfile import ZipFile


ROOT = Path(__file__).resolve().parents[1] / "target" / "p031"
SHA256 = "433e7c4f034d87fbe2353161e05f18646d7999452f801a4e1f0378522b9850ab"
SAMPLES = {
    "greeting": "Hello, world!",
    "reading": "Read at your own pace.",
    "negation": "Do not close the window until the download is complete.",
    "number": "The train leaves at 7:30 and costs 25 euros.",
    "condition": "If the connection fails, try again in 30 seconds.",
    "technical": "The cache stores up to 128 entries in memory.",
    "passive": "The file was deleted before it could be saved.",
    "ambiguity": "She sat on the bank of the river and read a book.",
}


def prepare():
    archive = ROOT / "en_zh.argosmodel"
    with archive.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != SHA256:
            raise ValueError("模型哈希不匹配")
    # 只读取四个固定数据文件，不加载包内的脚本或分句模型。
    out = ROOT / "model"
    out.mkdir(exist_ok=True)
    with ZipFile(archive) as source:
        for part in ("sentencepiece.model", "model/config.json", "model/model.bin",
                     "model/shared_vocabulary.json"):
            (out / Path(part).name).write_bytes(source.read("translate-en_zh-1_9/" + part))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--prepare", action="store_true", help="校验并提取模型后退出")
    parser.add_argument("--review", action="store_true", help="仅在终端查看固定样例的译文")
    args = parser.parse_args()
    if args.prepare:
        prepare()
        return
    sys.path.insert(0, str(ROOT / "runtime"))
    import psutil

    process = psutil.Process()
    base = process.memory_info().rss
    start = perf_counter_ns()
    import ctranslate2
    import sentencepiece

    model = ROOT / "model"
    tokenizer = sentencepiece.SentencePieceProcessor(model_file=str(model / "sentencepiece.model"))
    engine = ctranslate2.Translator(str(model), device="cpu", compute_type="int8",
                                  intra_threads=2, inter_threads=1)
    load = perf_counter_ns() - start
    print(f"load_ns={load} base_rss={base} loaded_rss={process.memory_info().rss}")
    with (ROOT / "timings.csv").open("w", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(("round", "case", "elapsed_ns", "han", "rss_bytes"))
        for repeat in range(11):
            for name, sample in SAMPLES.items():
                start = perf_counter_ns()
                tokens = tokenizer.encode(sample, out_type=str)
                result = engine.translate_batch([tokens], beam_size=4, max_decoding_length=128)
                # 源端词表无法解码部分中文目标词片，按目标词片的空格标记还原。
                output = "".join(result[0].hypotheses[0]).replace("▁", " ").strip()
                elapsed = perf_counter_ns() - start
                han = any("一" <= c <= "鿿" for c in output)
                writer.writerow((repeat, name, elapsed, int(han), process.memory_info().rss))
                if args.review and repeat == 0:
                    print(name, output)
    print(f"peak_rss={process.memory_info().peak_wset}")


if __name__ == "__main__":
    main()
