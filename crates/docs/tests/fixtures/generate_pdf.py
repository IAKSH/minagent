#!/usr/bin/env python3
"""Generate the hand-built PDF fixtures used by minagent-docs tests.

Only Python's standard library is required. The generated files are committed.
"""

from pathlib import Path

ROOT = Path(__file__).resolve().parent / "pdf"
ROOT.mkdir(parents=True, exist_ok=True)


def write_pdf(path: Path, objects: list[bytes]) -> None:
    data = bytearray(b"%PDF-1.4\n")
    offsets = []
    for index, obj in enumerate(objects, start=1):
        offsets.append(len(data))
        data += f"{index} 0 obj\n".encode() + obj + b"\nendobj\n"
    xref = len(data)
    data += f"xref\n0 {len(objects) + 1}\n".encode()
    data += b"0000000000 65535 f \n"
    for offset in offsets:
        data += f"{offset:010d} 00000 n \n".encode()
    data += (
        f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\n"
        f"startxref\n{xref}\n%%EOF\n"
    ).encode()
    path.write_bytes(data)


def empty_page() -> None:
    contents = b""
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>",
        f"<< /Length {len(contents)} >>\nstream\n".encode() + contents + b"endstream",
    ]
    write_pdf(ROOT / "empty_page.pdf", objects)


def chinese_text() -> None:
    text = "中文测试"
    cmap_entries = "\n".join(
        f"<{index:04X}> <{ord(character):04X}>"
        for index, character in enumerate(text, start=1)
    )
    to_unicode = (
        "/CIDInit /ProcSet findresource begin\n"
        "12 dict begin\n"
        "begincmap\n"
        "/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n"
        "/CMapName /Adobe-Identity-UCS def\n"
        "/CMapType 2 def\n"
        "1 begincodespacerange\n"
        "<0000> <FFFF>\n"
        "endcodespacerange\n"
        f"{len(text)} beginbfchar\n"
        f"{cmap_entries}\n"
        "endbfchar\n"
        "endcmap\n"
        "CMapName currentdict /CMap defineresource pop\n"
        "end\n"
        "end\n"
    ).encode("ascii")
    text_hex = "".join(f"{index:04X}" for index in range(1, len(text) + 1))
    contents = f"BT /F1 18 Tf 72 720 Td <{text_hex}> Tj ET\n".encode("ascii")
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
        f"<< /Length {len(contents)} >>\nstream\n".encode()
        + contents
        + b"endstream",
        b"<< /Type /Font /Subtype /Type0 /BaseFont /TestCJK /Encoding /Identity-H "
        b"/DescendantFonts [6 0 R] /ToUnicode 7 0 R >>",
        b"<< /Type /Font /Subtype /CIDFontType2 /BaseFont /TestCJK "
        b"/CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> "
        b"/FontDescriptor 8 0 R /DW 1000 >>",
        f"<< /Length {len(to_unicode)} >>\nstream\n".encode()
        + to_unicode
        + b"endstream",
        b"<< /Type /FontDescriptor /FontName /TestCJK /Flags 4 "
        b"/FontBBox [0 0 1000 1000] /ItalicAngle 0 /Ascent 800 /Descent -200 "
        b"/CapHeight 700 /StemV 80 >>",
    ]
    write_pdf(ROOT / "chinese.pdf", objects)


def long_text() -> None:
    text = "A" * 2_000
    contents = f"BT /F1 10 Tf 10 720 Td ({text}) Tj ET\n".encode("ascii")
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
        f"<< /Length {len(contents)} >>\nstream\n".encode() + contents + b"endstream",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    write_pdf(ROOT / "long_text.pdf", objects)


if __name__ == "__main__":
    empty_page()
    chinese_text()
    long_text()
    print(f"wrote PDF fixtures to {ROOT}")
