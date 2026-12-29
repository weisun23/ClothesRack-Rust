"""在 CI 的独立资料目录中运行原生窗口验收。每组只读取本轮的测试报告与指定示例图片。"""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def run(app, folder, report):
    failed = []
    with tempfile.TemporaryDirectory(prefix="rack-test-") as temp:
        samples = Path(temp)
        for group in ("workspace", "tools", "record", "note", "plus", "capture", "history", "ocr", "clipboard", "panel"):
            root = samples / group
            root.mkdir()
            print(f"正在验收 {group}", flush=True)
            try:
                code = subprocess.run([app, "--verify", f"--{group}-test"], cwd=root, timeout=290).returncode
            except subprocess.TimeoutExpired:
                code = -1
            files = list(root.glob("check-*/results.txt"))
            content = files[0].read_text(encoding="utf8") if len(files) == 1 else ""
            print(content, flush=True)
            if code or "通过" not in content:
                for error in root.glob("verify-error.txt"):
                    print(error.read_text(encoding="utf8").replace(str(samples), "$TEST"), flush=True)
                for log in root.glob("check-*/runtime.log"):
                    for line in log.read_text(encoding="utf8", errors="replace").splitlines()[-8:]:
                        print(line.replace(str(samples), "$TEST"))
                print(f"验收异常 {group} 退出码 {code}", file=sys.stderr, flush=True)
                failed.append(group)
                continue
            report.write(content.replace(str(samples), "$TEST"))
            if folder:
                for name in ("首页", "设置", "图片篮子", "文字信封", "搜索", "工作场景", "附注与分组", "结果挂回",
                             "工具箱", "工具-JSON", "工具-截图转表格", "工具-局域网传输", "工具-窄窗口", "英文首页",
                             "演示聚光灯", "录屏设置", "多段编辑-mp4", "桌面便签", "随手记", "截图美化", "聚光灯与放大标注", "挂架预览",
                             "长图取景", "取色与字号", "存储保留规则", "工具-提字", "工具-翻译", "工具-双图校对"):
                    path = files[0].parent / (name + ".png")
                    if path.is_file():
                        shutil.copyfile(path, folder / path.name)
    if failed:
        raise SystemExit("未通过的分组 " + "、".join(failed))


if __name__ == "__main__":
    output = Path(sys.argv[2]).resolve()
    folder = output / "screens"
    folder.mkdir(parents=True, exist_ok=True)
    with (output / "窗口验收.txt").open("w", encoding="utf8") as report:
        run(Path(sys.argv[1]).resolve(), folder, report)
