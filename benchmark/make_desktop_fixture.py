"""Generate the synthetic Zotero desktop benchmark input. No third-party data."""
import argparse
from pathlib import Path
import shutil


def pdf(index, extra_colors=(), *, text_y=740, rotation=0, contents=False, page_label=None):
    def page_content(label, color):
        content = (f"q {color} rg 75 440 450 250 re f Q\n"
                   f"BT /F1 14 Tf 50 {text_y} Td (Prometheia benchmark fixture {index:04d}{label}) Tj ET\n")
        if contents and label:
            content += "q 0.99 0.55 0.10 rg 75 40 450 95 re f Q\n"
        return f"<< /Length {len(content)} >>\nstream\n{content}endstream"

    def page(contents):
        orientation = f" /Rotate {rotation}" if rotation else ""
        return ("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources "
                f"<< /Font << /F1 4 0 R >> >> /Contents {contents} 0 R{orientation} >>")

    objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "",
        page(5),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        page_content("", "0.94 0.03 0.68"),
    ]
    children = ["3 0 R"]
    for physical_page, color in enumerate(extra_colors, 2):
        children.append(f"{len(objects) + 1} 0 R")
        objects.extend((page(len(objects) + 2), page_content(f" page {physical_page}", color)))
    objects[1] = f"<< /Type /Pages /Count {len(children)} /Kids [{' '.join(children)}] >>"
    if contents:
        if not extra_colors:
            raise ValueError("The contents fixture needs at least two pages.")
        tree = len(objects) + 1
        objects[0] = (f"<< /Type /Catalog /Pages 2 0 R /Outlines {tree} 0 R "
                      "/Names << /Dests << /Names [(procedure) [6 0 R /XYZ 40 90 null]] >> >> >>")
        objects.extend((
            f"<< /Type /Outlines /First {tree+1} 0 R /Last {tree+5} 0 R /Count 5 >>",
            f"<< /Title (Introduction) /Parent {tree} 0 R /Next {tree+2} 0 R /Dest [3 0 R /Fit] >>",
            f"<< /Title (Methods & calibration) /Parent {tree} 0 R /Prev {tree+1} 0 R /Next {tree+5} 0 R "
            f"/First {tree+3} 0 R /Last {tree+4} 0 R /Count -2 /Dest [6 0 R /Fit] >>",
            f"<< /Title (Footer procedure) /Parent {tree+2} 0 R /Next {tree+4} 0 R /Dest (procedure) >>",
            f"<< /Title (Missing target) /Parent {tree+2} 0 R /Prev {tree+3} 0 R /Dest (missing) >>",
            f"<< /Title (External appendix) /Parent {tree} 0 R /Prev {tree+2} 0 R "
            "/A << /S /URI /URI (https://example.org/) >> >>",
        ))
        objects[2] = objects[2][:-2] + f"/Annots [{len(objects)+1} 0 R] >>"
        objects.append("<< /Type /Annot /Subtype /Link /Rect [50 730 310 750] "
                       "/Border [0 0 0] /Contents (Jump to footer procedure) /Dest (procedure) >>")
    if page_label:
        prefix = (b"\xfe\xff" + page_label.encode("utf-16-be")).hex()
        objects[0] = objects[0][:-2] + f"/PageLabels << /Nums [0 << /P <{prefix}> /S /D >>] >> >>"
    data = "%PDF-1.4\n"
    offsets = []
    for i, body in enumerate(objects, 1):
        offsets.append(len(data))
        data += f"{i} 0 obj\n{body}\nendobj\n"
    xref = len(data)
    size = len(objects) + 1
    data += f"xref\n0 {size}\n0000000000 65535 f \n"
    data += "".join(f"{offset:010d} 00000 n \n" for offset in offsets)
    return (data + f"trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").encode()


def generate(directory, runtime_directory, reference_count, reader_pdf=None):
    (directory / "pdf").mkdir(parents=True, exist_ok=True)
    records = []
    for i in range(reference_count):
        fields = [
            f"title={{Quartz{i:04d} calibration trial}}",
            "author={Example, Alex}",
            "journal={Synthetic Studies}",
            "year={2025}",
            "abstract={Synthetic calibration and navigation methods for a controlled desktop benchmark.}",
        ]
        if i < 20:
            filename = f"fixture-{i:04d}.pdf"
            destination = directory / "pdf" / filename
            if i == 0 and reader_pdf:
                shutil.copyfile(reader_pdf, destination)
            else:
                destination.write_bytes(pdf(i))
            fields.append(f"file={{:{runtime_directory / 'pdf' / filename}:application/pdf}}")
        records.append(f"@article{{qa{i:04d},\n " + ",\n ".join(fields) + "\n}")
    (directory / "library.bib").write_text("\n\n".join(records) + "\n", encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    parser.add_argument("--runtime-directory", type=Path, help="Absolute fixture path seen by Zotero")
    parser.add_argument("--references", type=int, default=500,
                        help="Number of references to generate, including the 20 PDF records")
    parser.add_argument("--reader-pdf", type=Path,
                        help="Replace the first PDF with an image-heavy atlas from make_reader_fixture.py")
    args = parser.parse_args()
    if args.references < 20:
        parser.error("--references must be at least 20")
    generate(args.directory, args.runtime_directory or args.directory.resolve(), args.references, args.reader_pdf)
