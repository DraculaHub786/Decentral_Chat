"""Recover structure from PDFs: real headings and lists, editable slides."""
import io
import re
from collections import Counter

MARKER = re.compile(r"^\s*(?:([•●◦▪‣∙\uf0b7*–-])|(\d{1,2}[.)]))\s+")


def add_docx_semantics(path):
    """Tag pdf2docx paragraphs as headings/lists; run formatting is kept."""
    from docx import Document
    doc = Document(path)
    sizes = Counter()
    for p in doc.paragraphs:
        for r in p.runs:
            if r.font.size:
                sizes[r.font.size.pt] += len(r.text)
    if not sizes:
        return
    body = sizes.most_common(1)[0][0]
    levels = sorted((s for s in sizes if s >= body * 1.15), reverse=True)[:3]
    for p in doc.paragraphs:
        text = p.text.strip()
        if not text:
            continue
        match = MARKER.match(p.text)
        size = max((r.font.size.pt for r in p.runs if r.font.size), default=body)
        if match and "\n" not in text:
            p.style = doc.styles["List Bullet" if match[1] else "List Number"]
            remaining = match.end()
            for r in p.runs:
                cut = min(remaining, len(r.text))
                if cut:
                    r.text = r.text[cut:]
                    remaining -= cut
        elif size in levels and len(text) < 150:
            p.style = doc.styles[f"Heading {levels.index(size) + 1}"]
    doc.save(path)


def _paragraphs(block):
    """Join wrapped lines; a list marker starts a new paragraph."""
    paras = []
    for line in block["lines"]:
        spans = [dict(s) for s in line["spans"] if s["text"]]
        text = "".join(s["text"] for s in spans)
        if not text.strip():
            continue
        match = MARKER.match(text)
        if match:
            remaining = match.end()
            for s in spans:
                cut = min(remaining, len(s["text"]))
                s["text"] = s["text"][cut:]
                remaining -= cut
            paras.append(("bullet" if match[1] else "number", spans))
        elif paras and abs(paras[-1][1][-1]["size"] - spans[0]["size"]) < 1:
            paras[-1][1][-1]["text"] = paras[-1][1][-1]["text"].rstrip() + " "
            paras[-1][1].extend(spans)
        else:
            paras.append((None, spans))
    return paras


def _write(frame, paras):
    from pptx.dml.color import RGBColor
    from pptx.oxml.ns import qn
    from pptx.util import Pt
    frame.word_wrap = True
    for i, (kind, spans) in enumerate(paras):
        para = frame.paragraphs[0] if i == 0 else frame.add_paragraph()
        if kind:
            ppr = para._p.get_or_add_pPr()
            ppr.set("marL", "228600")
            ppr.set("indent", "-228600")
            if kind == "bullet":
                mark = ppr.makeelement(qn("a:buChar"), {"char": "•"})
            else:
                mark = ppr.makeelement(qn("a:buAutoNum"), {"type": "arabicPeriod"})
            ppr.append(mark)
        for span in spans:
            if not span["text"]:
                continue
            run = para.add_run()
            run.text = span["text"]
            font = run.font
            font.name = span["font"].split("+")[-1].split("-")[0]
            font.size = Pt(span["size"])
            font.bold = bool(span["flags"] & 16)
            font.italic = bool(span["flags"] & 2)
            font.color.rgb = RGBColor.from_string(f"{span['color']:06X}")


def pdf_to_pptx(source, dest):
    """One slide per page: title, text boxes, lists, tables, images."""
    import fitz
    from pptx import Presentation
    from pptx.util import Pt
    pdf = fitz.open(source)
    deck = Presentation()
    deck.slide_width = Pt(pdf[0].rect.width)
    deck.slide_height = Pt(pdf[0].rect.height)
    found = False
    for page in pdf:
        slide = deck.slides.add_slide(deck.slide_layouts[5])  # Title Only
        title = slide.shapes.title
        tables = page.find_tables().tables
        blocks = page.get_text("dict", sort=True)["blocks"]
        texts = [b for b in blocks if b["type"] == 0 and not any(
            fitz.Rect(t.bbox).intersects(fitz.Rect(b["bbox"])) for t in tables)]
        texts = [(b, _paragraphs(b)) for b in texts]
        texts = [(b, p) for b, p in texts if p]
        merged = []  # consecutive list items share one text box
        for block, paras in texts:
            if merged and paras[0][0] and merged[-1][1][-1][0]:
                box = fitz.Rect(merged[-1][0]["bbox"]) | fitz.Rect(block["bbox"])
                merged[-1] = ({"bbox": tuple(box)}, merged[-1][1] + paras)
            else:
                merged.append((block, paras))
        texts = merged
        sizes = [p[0][1][0]["size"] for _, p in texts]
        head = sizes.index(max(sizes)) if sizes else None

        def place(shape, box):
            x0, y0, x1, y1 = box
            shape.left, shape.top = Pt(x0), Pt(y0)
            # Slide fonts run wider than PDF fonts, so leave room to the right.
            shape.width = Pt(max(x1 - x0 + 8, page.rect.width - x0 - 36))
            shape.height = Pt(y1 - y0 + 4)

        for i, (block, paras) in enumerate(texts):
            found = True
            if i == head:
                shape = title
            else:
                shape = slide.shapes.add_textbox(0, 0, 1, 1)
            place(shape, block["bbox"])
            _write(shape.text_frame, paras)
            for para in shape.text_frame.paragraphs:
                para.alignment = 1  # left, overriding the centred title layout
        if head is None:
            title._element.getparent().remove(title._element)
        for table in tables:
            rows = table.extract()
            keep = [c for c in range(len(rows[0])) if any(r[c] for r in rows)]
            if not keep:
                continue
            rows = [[r[c] for c in keep] for r in rows]
            x0, y0, x1, y1 = table.bbox
            grid = slide.shapes.add_table(
                len(rows), len(rows[0]), Pt(x0), Pt(y0),
                Pt(x1 - x0), Pt(y1 - y0)).table
            for r, row in enumerate(rows):
                for c, value in enumerate(row):
                    grid.cell(r, c).text = value or ""
                    grid.cell(r, c).text_frame.paragraphs[0].font.size = Pt(11)
            found = True
        for block in blocks:
            if block["type"] == 1:
                x0, y0, x1, y1 = block["bbox"]
                slide.shapes.add_picture(io.BytesIO(block["image"]), Pt(x0),
                                         Pt(y0), Pt(x1 - x0), Pt(y1 - y0))
                found = True
    if not found:
        raise ValueError("No extractable content; scanned PDFs need OCR first")
    deck.save(dest)
