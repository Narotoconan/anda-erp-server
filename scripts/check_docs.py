"""检查本仓库 Markdown 的本地行内链接、标题引用、围栏和 JSON 示例。"""

import json
import re
import sys
from pathlib import Path
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[1]
FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})(.*)$")
HEADING = re.compile(r"^ {0,3}#{1,6}\s+(.+)$")
LINK = re.compile(r"\[[^\]]*\]\(\s*(?:<([^>]+)>|([^\s)]+))")


def slug(title: str) -> str:
    """项目中的标题使用中英文、数字、空格与连字符，如 3.9.1 目标。"""
    title = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", title)
    return re.sub(r"[^\w -]", "", title.lower().strip()).replace(" ", "-")


def reject_constant(value: str):
    raise ValueError(f"JSON 不允许 {value}")


def scan(path: Path, errors: list[str]):
    lines = path.read_text(encoding="utf-8-sig").splitlines()
    headings, links = set(), []
    marker = ""
    examples = 0
    for number, line in enumerate(lines, 1):
        if marker:
            # 结束围栏必须与开头同字符，长度不得更短。
            if re.fullmatch(rf" {{0,3}}{marker[0]}{{{len(marker)},}}\s*", line):
                if language == "json":
                    examples += 1
                    try:
                        json.loads("\n".join(lines[start:number - 1]), parse_constant=reject_constant)
                    except json.JSONDecodeError as exc:
                        errors.append(f"{path}:{start + exc.lineno} JSON 格式错误 {exc.msg}")
                    except ValueError as exc:
                        errors.append(f"{path}:{start} {exc}")
                marker = ""
            continue

        if match := FENCE.match(line):
            marker = match[1]
            language = match[2].strip().lower()
            start = number
            continue

        if heading := HEADING.match(line):
            base = slug(heading[1])
            name = base
            suffix = 0
            while name in headings:
                suffix += 1
                name = f"{base}-{suffix}"
            headings.add(name)

        prose = re.sub(r"(`+).*?\1", "", line)
        for link in LINK.finditer(prose):
            links.append((number, link[1] or link[2]))

    if marker:
        errors.append(f"{path}:{start} 代码围栏未闭合")
    return headings, links, examples


def check(root: Path) -> int:
    sources = [root / "README.md", root / "AGENTS.md"]
    for folder in ("docs", ".agents/skills/erp-development"):
        sources.extend(sorted((root / folder).rglob("*.md")))

    errors = []
    documents = {path: scan(path, errors) for path in sources}
    count = 0
    for source, (_, links, _) in documents.items():
        for number, href in links:
            location = f"{source.relative_to(root)}:{number}"
            try:
                url = urlsplit(href)
                if url.scheme or url.netloc:
                    continue
                count += 1
                base = root if url.path.startswith("/") else source.parent
                target = (base / unquote(url.path).lstrip("/")).resolve() if url.path else source
                if not target.is_relative_to(root) or not target.exists():
                    errors.append(f"{location} 本地目标不存在或超出仓库 {href}")
                elif url.fragment and target.suffix.lower() == ".md":
                    # Loco 等参考资料仅在需要核对标题时读取。
                    if target not in documents:
                        headings, _, _ = scan(target, [])
                    else:
                        headings = documents[target][0]
                    if unquote(url.fragment) not in headings:
                        errors.append(f"{location} 未找到标题锚点 {href}")
            except (ValueError, OSError) as exc:
                errors.append(f"{location} 无法解析链接 {href} ({exc})")

    examples = sum(doc[2] for doc in documents.values())
    for error in errors:
        print(error, file=sys.stderr)
    print(f"检查 {len(documents)} 份文档、{count} 个本地链接、{examples} 个 JSON 示例，"
          f"发现 {len(errors)} 个问题。")
    return int(bool(errors))


if __name__ == "__main__":
    sys.exit(check(ROOT))
