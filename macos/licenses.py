"""检查两种架构实际构建的依赖，并将许可原文随应用打包。与 Windows 本地打包策略一致。"""
import json
from pathlib import Path
import re
import subprocess
import sys


def cargo(*args):
    return subprocess.check_output(["cargo", *args, "--locked", "--no-default-features"], encoding="utf-8")


def license_files(package, packages):
    name, version, license_id = package["name"], package["version"], package["license"] or ""
    folder = Path(package["manifest_path"]).parent
    if version == "0.67.0" and name in {"jsonschema-graph", "jsonschema-regex", "jsonschema-value"}:
        folder = Path(packages["jsonschema", "v" + version]["manifest_path"]).parent
    if name in {"vsimd", "uuid-simd"} and version == "0.8.0" and license_id == "MIT":
        return [Path("tools/LICENSE-simd.txt")]
    if name == "bytecount" and "MIT" in license_id:
        return [folder / "LICENSE.MIT"]
    if license_id in {"BSD-2-Clause", "BSD-3-Clause", "Unicode-3.0", "Zlib"} or name == "quircs":
        files = [folder / "LICENSE"]
        if not re.search("Redistribution and use|UNICODE LICENSE V3|This notice may not be removed|Permission to use, copy, modify",
                         files[0].read_text(encoding="utf8")):
            raise ValueError(f"{name} 许可未通过检查")
        return files
    if name in {"similar", "ryu", "constant_time_eq", "zopfli", "unicode-general-category"} and "Apache-2.0" in license_id:
        filename = "LICENSE" if name in {"similar", "unicode-general-category"} else (
            "COPYING" if name == "zopfli" else "LICENSE-APACHE")
        files = [folder / filename]
        if "END OF TERMS AND CONDITIONS" not in files[0].read_text(encoding="utf8"):
            raise ValueError(f"{name} 的 Apache 许可不完整")
        if (folder / "NOTICE").is_file():
            files.append(folder / "NOTICE")
        return files
    if not re.search(r"\bMIT\b", license_id):
        raise ValueError(f"需要复核 {name} {version} 的许可 {license_id}")
    files = sorted(p for p in folder.iterdir() if p.is_file() and re.fullmatch(
        r"LICENSE[-_](MIT|UNICODE|WHATWG)(\.(txt|md))?", p.name, re.I))
    if not any("MIT" in f.name.upper() for f in files):
        files = sorted(p for p in folder.iterdir() if p.is_file() and re.fullmatch(r"LICENSE(\.(txt|md))?", p.name, re.I))
        if len(files) != 1 or "permission is hereby granted" not in files[0].read_text(encoding="utf8").lower():
            raise ValueError(f"未找到 {name} 的 MIT 许可原文")
    if name in {"encoding_rs", "chardetng"}:
        files.append(folder / "COPYRIGHT")
    if "Unicode-3.0" in license_id and not any("UNICODE" in file.name.upper() for file in files):
        raise ValueError(f"{name} 缺少 Unicode 许可")
    return files


def main():
    packages = {}
    needed = set()
    for target in ("aarch64-apple-darwin", "x86_64-apple-darwin"):
        metadata = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", target))
        packages.update({(p["name"], "v" + p["version"]): p for p in metadata["packages"]})
        tree = cargo("tree", "--target", target, "--edges", "normal,build", "--prefix", "none", "--format", "{p}")
        needed.update(tuple(line.split()[:2]) for line in tree.splitlines() if line.strip())
    if not needed or not needed.issubset(packages):
        raise ValueError("实际构建依赖不完整")
    parts = [Path(f).read_text(encoding="utf-8-sig") for f in ("NOTICE", "LICENSE")]
    for key in sorted(needed):
        package = packages[key]
        if not package["source"]:
            continue
        parts.append(" ".join(key) + "    " + str(package["license"]))
        parts.extend(file.read_text(encoding="utf-8-sig") for file in license_files(package, packages))
    Path(sys.argv[1]).write_text("\n\n".join(parts), encoding="utf8")
    print(f"两种架构实际构建软件包共 {len(needed)} 项，许可已收集")


if __name__ == "__main__":
    main()
