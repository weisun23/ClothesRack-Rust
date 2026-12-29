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
        groups = ("shell", "workspace", "tools", "record", "note", "plus", "capture", "history", "ocr", "clipboard",
                  "panel", "gallery", "organize", "parity", "import")
        for group in groups:
            report.write(f"\n[{group}]\n")
            root = samples / group
            root.mkdir()
            print(f"正在验收 {group}", flush=True)
            with subprocess.Popen([app, "--verify", f"--{group}-test"], cwd=root, stdin=subprocess.DEVNULL) as task:
                try:
                    code = task.wait(timeout=275 if group in ("tools", "parity") else 155)
                except subprocess.TimeoutExpired:
                    # 只对刚刚创建的合成验收进程采样，不收集桌面内容和其他进程的信息。
                    sample = root / "main-thread.txt"
                    try:
                        subprocess.run(["/usr/bin/sample", str(task.pid), "1", "10", "-file", sample],
                                       timeout=12, capture_output=True, check=False)
                        if sample.exists():
                            stack = sample.read_text(encoding="utf8", errors="replace").split("Call graph:")[-1]
                            # 最内层才是阻塞调用。保留各线程的栈底，避免长 Rust 符号挡住系统等待点。
                            stack = stack.split("Total number in stack")[0]
                            for line in stack.splitlines()[:230]:
                                frame = line.strip().lstrip("+ :!|").strip().split("  [0x")[0]
                                if frame and not ("_R" in frame and len(frame) > 150):
                                    print(frame[:190], flush=True)
                    except (OSError, subprocess.TimeoutExpired) as error:
                        print("采样失败", type(error).__name__, flush=True)
                    task.kill()
                    task.wait()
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
                             "搜索侧边预览", "新春设置", "主题总览", "视频定位", "贴图管理", "截图卡片展开", "对比-2", "长图取景", "取色与字号", "存储保留规则", "工具-提字", "工具-翻译", "工具-双图校对"):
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
