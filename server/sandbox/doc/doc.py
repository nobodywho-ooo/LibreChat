"""doc: read documents as Markdown.

    doc read FILE [--pages A-B] [--offset N] [--limit N]

PDFs go through pdftotext, Word documents through python-docx, spreadsheets
through openpyxl and presentations through python-pptx. Plain text is printed
as it is. Long output comes in parts; the last line says how to continue.
"""

import argparse
import hashlib
import os
import re
import subprocess
import sys
from pathlib import Path

DEFAULT_LIMIT = 12_000
MAX_SHEET_ROWS = 1_000


class DocError(Exception):
    pass


class PageRange:
    def __init__(self, first: int, last: int):
        if first < 1 or last < first:
            raise DocError(f"invalid page range {first}-{last}")
        self.first = first
        self.last = last

    @classmethod
    def parse(cls, raw: str) -> "PageRange":
        match = re.fullmatch(r"(\d+)(?:-(\d+))?", raw.strip())
        if not match:
            raise DocError(f"invalid page range {raw!r}; use for example 3 or 3-5")
        first = int(match.group(1))
        return cls(first, int(match.group(2) or first))

    def __str__(self) -> str:
        return f"{self.first}-{self.last}"


class MarkdownTable:
    @staticmethod
    def format(rows: list[list[str]]) -> str:
        width = max((len(row) for row in rows), default=0)
        if width == 0:
            return ""
        cells = [[MarkdownTable.escape(cell) for cell in row] + [""] * (width - len(row)) for row in rows]
        lines = ["| " + " | ".join(cells[0]) + " |", "|" + " --- |" * width]
        lines += ["| " + " | ".join(row) + " |" for row in cells[1:]]
        return "\n".join(lines)

    @staticmethod
    def escape(cell: str) -> str:
        return cell.replace("|", "\\|").replace("\r", "").replace("\n", "<br>").strip()


class PdfReader:
    @staticmethod
    def convert(path: Path, pages: PageRange | None) -> str:
        command = ["pdftotext", "-layout", "-enc", "UTF-8"]
        first = 1
        if pages:
            command += ["-f", str(pages.first), "-l", str(pages.last)]
            first = pages.first
        result = subprocess.run(command + [str(path), "-"], capture_output=True, text=True)
        if result.returncode != 0:
            raise DocError(result.stderr.strip() or "pdftotext failed")
        texts = result.stdout.split("\f")
        if texts and not texts[-1].strip():
            texts.pop()
        if not any(text.strip() for text in texts):
            return "(This PDF has no text layer; it is probably scanned.)"
        sections = []
        for number, text in enumerate(texts, start=first):
            body = "\n".join(line.rstrip() for line in text.strip("\n").splitlines())
            sections.append(f"## Page {number}\n\n{body}")
        return "\n\n".join(sections)


class DocxReader:
    @staticmethod
    def convert(path: Path) -> str:
        import docx
        from docx.table import Table
        from docx.text.paragraph import Paragraph

        document = docx.Document(str(path))
        blocks = []
        for child in document.element.body.iterchildren():
            tag = child.tag.rsplit("}", 1)[-1]
            if tag == "p":
                line = DocxReader.format_paragraph(Paragraph(child, document))
                if line:
                    blocks.append(line)
            elif tag == "tbl":
                table = Table(child, document)
                rows = [[cell.text for cell in row.cells] for row in table.rows]
                if rows:
                    blocks.append(MarkdownTable.format(rows))
        return "\n\n".join(blocks)

    @staticmethod
    def format_paragraph(paragraph) -> str:
        text = paragraph.text.strip()
        if not text:
            return ""
        style = (paragraph.style.name if paragraph.style is not None else "") or ""
        if style == "Title":
            return f"# {text}"
        heading = re.fullmatch(r"Heading (\d)", style)
        if heading:
            return "#" * min(int(heading.group(1)) + 1, 6) + f" {text}"
        is_numbered = paragraph._p.pPr is not None and paragraph._p.pPr.numPr is not None
        if style.startswith("List Number"):
            return f"1. {text}"
        if style.startswith("List") or is_numbered:
            return f"- {text}"
        return text


class XlsxReader:
    @staticmethod
    def convert(path: Path) -> str:
        import openpyxl

        workbook = openpyxl.load_workbook(str(path), read_only=True, data_only=True)
        sections = []
        for sheet in workbook.worksheets:
            rows = []
            skipped = 0
            for row in sheet.iter_rows(values_only=True):
                values = ["" if value is None else str(value) for value in row]
                while values and values[-1] == "":
                    values.pop()
                if not values:
                    continue
                if len(rows) < MAX_SHEET_ROWS:
                    rows.append(values)
                else:
                    skipped += 1
            section = f"## Sheet: {sheet.title}\n\n" + (MarkdownTable.format(rows) if rows else "(empty)")
            if skipped:
                section += f"\n\n({skipped} more rows not shown; read the file with openpyxl to see them.)"
            sections.append(section)
        workbook.close()
        return "\n\n".join(sections)


class PptxReader:
    @staticmethod
    def convert(path: Path) -> str:
        import pptx

        presentation = pptx.Presentation(str(path))
        sections = []
        for number, slide in enumerate(presentation.slides, start=1):
            title = slide.shapes.title.text.strip() if slide.shapes.title is not None else ""
            lines = [f"## Slide {number}" + (f": {title}" if title else "")]
            for shape in slide.shapes:
                if shape == slide.shapes.title:
                    continue
                if shape.has_text_frame:
                    for paragraph in shape.text_frame.paragraphs:
                        text = "".join(run.text for run in paragraph.runs).strip()
                        if text:
                            lines.append("  " * paragraph.level + f"- {text}")
                elif shape.has_table:
                    rows = [[cell.text for cell in row.cells] for row in shape.table.rows]
                    lines.append(MarkdownTable.format(rows))
            if slide.has_notes_slide:
                notes = slide.notes_slide.notes_text_frame.text.strip()
                if notes:
                    lines.append(f"Notes: {notes}")
            sections.append("\n\n".join(lines))
        return "\n\n".join(sections)


class TextReader:
    @staticmethod
    def convert(path: Path) -> str:
        data = path.read_bytes()
        if b"\0" in data[:8192]:
            raise DocError(f"{path.name} is a binary file that doc cannot read as text")
        return data.decode("utf-8", errors="replace")


class Converter:
    @staticmethod
    def convert(path: Path, pages: PageRange | None) -> str:
        suffix = path.suffix.lower()
        if pages and suffix != ".pdf":
            raise DocError("--pages works only for PDFs")
        if suffix == ".pdf":
            return PdfReader.convert(path, pages)
        if suffix == ".docx":
            return DocxReader.convert(path)
        if suffix in {".xlsx", ".xlsm"}:
            return XlsxReader.convert(path)
        if suffix == ".pptx":
            return PptxReader.convert(path)
        if suffix in {".doc", ".xls", ".ppt"}:
            raise DocError(f"{suffix} is an old Office format that doc cannot read yet")
        return TextReader.convert(path)

    @staticmethod
    def convert_cached(path: Path, pages: PageRange | None) -> str:
        stat = path.stat()
        key = f"{path.resolve()}\0{stat.st_size}\0{stat.st_mtime_ns}\0{pages or ''}"
        cache_dir = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "doc"
        cached = cache_dir / (hashlib.sha256(key.encode()).hexdigest() + ".md")
        if cached.exists():
            return cached.read_text(encoding="utf-8")
        markdown = Converter.convert(path, pages)
        try:
            cache_dir.mkdir(parents=True, exist_ok=True)
            cached.write_text(markdown, encoding="utf-8")
        except OSError:
            pass
        return markdown


class Reader:
    @staticmethod
    def read(path: Path, pages: PageRange | None, offset: int, limit: int) -> str:
        if not path.exists():
            raise DocError(f"{path} does not exist")
        if path.is_dir():
            raise DocError(f"{path} is a folder; list it with ls")
        markdown = Converter.convert_cached(path, pages)
        part = markdown[offset : offset + limit]
        end = offset + len(part)
        if offset == 0 and end >= len(markdown):
            return part
        if offset >= len(markdown):
            return f"[Nothing at offset {offset}: the document has {len(markdown):,} characters.]"
        footer = f"\n\n[Showing characters {offset + 1:,}-{end:,} of {len(markdown):,}."
        if end < len(markdown):
            continue_with = f"doc read {Reader.quote(path)} --offset {end}"
            if pages:
                continue_with += f" --pages {pages}"
            footer += f" Continue with: {continue_with}"
        return part + footer + "]"

    @staticmethod
    def quote(path: Path) -> str:
        text = str(path)
        return text if re.fullmatch(r"[\w./-]+", text) else "'" + text.replace("'", "'\\''") + "'"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="doc", description="Read documents as Markdown.")
    commands = parser.add_subparsers(dest="command", required=True)
    read = commands.add_parser("read", help="print a document as Markdown")
    read.add_argument("file", type=Path)
    read.add_argument("--pages", help="PDF pages to read, for example 3 or 3-5")
    read.add_argument("--offset", type=int, default=0, help="character to start at")
    read.add_argument("--limit", type=int, default=DEFAULT_LIMIT, help="characters to print")
    args = parser.parse_args(argv)
    try:
        pages = PageRange.parse(args.pages) if args.pages else None
        if args.offset < 0 or args.limit < 1:
            raise DocError("--offset must be 0 or more and --limit 1 or more")
        print(Reader.read(args.file, pages, args.offset, args.limit))
        return 0
    except DocError as err:
        print(f"doc: {err}", file=sys.stderr)
        return 2
    except Exception as err:
        print(f"doc: could not read {args.file}: {err}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
