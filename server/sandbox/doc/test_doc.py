import io
import os
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

import doc


def run_doc(*args: str) -> tuple[int, str, str]:
    out, err = io.StringIO(), io.StringIO()
    with redirect_stdout(out), redirect_stderr(err):
        code = doc.main(list(args))
    return code, out.getvalue(), err.getvalue()


def write_pdf(path: Path, pages: list[str]) -> None:
    objects = ["<< /Type /Catalog /Pages 2 0 R >>"]
    kids = " ".join(f"{3 + index * 2} 0 R" for index in range(len(pages)))
    objects.append(f"<< /Type /Pages /Kids [{kids}] /Count {len(pages)} >>")
    font = 3 + len(pages) * 2
    for index, text in enumerate(pages):
        content = f"BT /F1 24 Tf 72 720 Td ({text}) Tj ET"
        objects.append(
            f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
            f"/Resources << /Font << /F1 {font} 0 R >> >> /Contents {4 + index * 2} 0 R >>"
        )
        objects.append(f"<< /Length {len(content)} >>\nstream\n{content}\nendstream")
    objects.append("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
    body = b"%PDF-1.4\n"
    offsets = []
    for number, obj in enumerate(objects, start=1):
        offsets.append(len(body))
        body += f"{number} 0 obj\n{obj}\nendobj\n".encode()
    xref = len(body)
    body += f"xref\n0 {len(objects) + 1}\n0000000000 65535 f \n".encode()
    body += "".join(f"{offset:010d} 00000 n \n" for offset in offsets).encode()
    body += f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
    path.write_bytes(body)


class DocReadTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.root = Path(self.dir.name)
        os.environ["XDG_CACHE_HOME"] = str(self.root / "cache")

    def tearDown(self):
        self.dir.cleanup()

    def test_a_pdf_reads_page_by_page(self):
        path = self.root / "report.pdf"
        write_pdf(path, ["First page", "Second page", "Third page"])
        code, out, _ = run_doc("read", str(path))
        self.assertEqual(code, 0)
        self.assertIn("## Page 1\n\nFirst page", out)
        self.assertIn("## Page 3\n\nThird page", out)
        code, out, _ = run_doc("read", str(path), "--pages", "2")
        self.assertEqual(out.strip(), "## Page 2\n\nSecond page")

    def test_a_word_document_keeps_headings_lists_and_tables(self):
        import docx

        document = docx.Document()
        document.add_heading("Plan", level=1)
        document.add_paragraph("Ship it in March.")
        document.add_paragraph("Hire two people", style="List Bullet")
        table = document.add_table(rows=2, cols=2)
        table.cell(0, 0).text, table.cell(0, 1).text = "Quarter", "Budget"
        table.cell(1, 0).text, table.cell(1, 1).text = "Q1", "10 | 20"
        path = self.root / "plan.docx"
        document.save(path)

        code, out, _ = run_doc("read", str(path))
        self.assertEqual(code, 0)
        self.assertIn("## Plan", out)
        self.assertIn("Ship it in March.", out)
        self.assertIn("- Hire two people", out)
        self.assertIn("| Quarter | Budget |", out)
        self.assertIn("| Q1 | 10 \\| 20 |", out)

    def test_a_spreadsheet_becomes_one_table_per_sheet(self):
        import openpyxl

        workbook = openpyxl.Workbook()
        workbook.active.title = "Costs"
        workbook.active.append(["Item", "Price"])
        workbook.active.append(["Laptop", 1200])
        workbook.create_sheet("Empty")
        path = self.root / "costs.xlsx"
        workbook.save(path)

        code, out, _ = run_doc("read", str(path))
        self.assertEqual(code, 0)
        self.assertIn("## Sheet: Costs\n\n| Item | Price |\n| --- | --- |\n| Laptop | 1200 |", out)
        self.assertIn("## Sheet: Empty\n\n(empty)", out)

    def test_a_presentation_lists_its_slides(self):
        import pptx

        presentation = pptx.Presentation()
        slide = presentation.slides.add_slide(presentation.slide_layouts[1])
        slide.shapes.title.text = "Roadmap"
        slide.placeholders[1].text_frame.text = "Launch in spring"
        slide.notes_slide.notes_text_frame.text = "Mention the budget."
        path = self.root / "deck.pptx"
        presentation.save(path)

        code, out, _ = run_doc("read", str(path))
        self.assertEqual(code, 0)
        self.assertIn("## Slide 1: Roadmap", out)
        self.assertIn("- Launch in spring", out)
        self.assertIn("Notes: Mention the budget.", out)

    def test_long_output_comes_in_parts(self):
        path = self.root / "notes.txt"
        path.write_text("x" * 25)
        code, out, _ = run_doc("read", str(path), "--limit", "10")
        self.assertEqual(code, 0)
        self.assertTrue(out.startswith("x" * 10))
        self.assertIn(f"Continue with: doc read {path} --offset 10", out)
        code, out, _ = run_doc("read", str(path), "--offset", "20", "--limit", "10")
        self.assertTrue(out.startswith("x" * 5))
        self.assertNotIn("Continue with", out)

    def test_problems_are_one_line_errors(self):
        code, _, err = run_doc("read", str(self.root / "missing.pdf"))
        self.assertEqual(code, 2)
        self.assertIn("does not exist", err)

        broken = self.root / "broken.docx"
        broken.write_bytes(b"not a zip")
        code, _, err = run_doc("read", str(broken))
        self.assertEqual(code, 1)
        self.assertTrue(err.startswith("doc: could not read"))
        self.assertNotIn("Traceback", err)

        binary = self.root / "photo.png"
        binary.write_bytes(b"\x89PNG\r\n\x1a\n\0\0")
        code, _, err = run_doc("read", str(binary))
        self.assertEqual(code, 2)
        self.assertIn("binary file", err)

        code, _, err = run_doc("read", str(broken), "--pages", "2")
        self.assertEqual(code, 2)
        self.assertIn("only for PDFs", err)


if __name__ == "__main__":
    unittest.main()
