"""Generate a synthetic image-heavy PDF with a searchable text layer. Requires Pillow."""
import argparse
import random
from io import BytesIO
from pathlib import Path

from PIL import Image


def make_pdf(destination):
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]

    def append(body):
        objects.append(body)
        return len(objects)

    def stream(content, attributes=""):
        header = f"<< {attributes} /Length {len(content)} >>\nstream\n".encode()
        return header + content + b"\nendstream"

    colors = ("1 0 .70", "0 .85 .15", "0 .45 1")
    rng = random.Random(491)
    width, height = 1000, 1200
    pages = []
    for number in range(1, 73):
        pixels = rng.randbytes(width * height * 3)
        picture = Image.frombytes("RGB", (width, height), pixels)
        compressed = BytesIO()
        picture.save(compressed, "JPEG", quality=81, optimize=True)
        image = append(stream(compressed.getvalue(),
                              f"/Type /XObject /Subtype /Image /Width {width} /Height {height} "
                              "/ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode"))
        phrase = "landmark recovery protocol" if number in (3, 17, 36, 72) else "Observations from the atlas"
        marker = colors[(number - 1) % len(colors)]
        contents = append(stream(f"""
q 506 0 0 610 53 89 cm /Im0 Do Q
{marker} rg 53 719 506 28 re f
0.1 0.1 0.12 rg
BT /F1 14 Tf 53 761 Td (Field atlas - page {number:02d}) Tj ET
BT /F1 12 Tf 53 66 Td ({phrase}) Tj ET
""".encode()))
        pages.append(append(
            f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources "
            f"<< /Font << /F1 3 0 R >> /XObject << /Im0 {image} 0 R >> >> /Contents {contents} 0 R >>".encode()
        ))
    children = " ".join(f"{page} 0 R" for page in pages)
    objects[1] = f"<< /Type /Pages /Count {len(pages)} /Kids [{children}] >>".encode()

    with destination.open("wb") as file:
        file.write(b"%PDF-1.4\n")
        offsets = []
        for number, body in enumerate(objects, 1):
            offsets.append(file.tell())
            file.write(f"{number} 0 obj\n".encode() + body + b"\nendobj\n")
        xref = file.tell()
        size = len(objects) + 1
        file.write(f"xref\n0 {size}\n0000000000 65535 f \n".encode())
        for offset in offsets:
            file.write(f"{offset:010d} 00000 n \n".encode())
        file.write(f"trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    make_pdf(parser.parse_args().destination)
