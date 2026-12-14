# Converter Fix

Patch file: `converter-fix-v2.patch`

## What it fixes

| Problem | Fix |
|---|---|
| PDF → Word lost headings and lists | Headings (from font size) and bulleted/numbered lists now get real Word styles |
| PDF → Word could silently fall back to plain paragraphs | The plain-text fallback is removed |
| PDF → PowerPoint was not supported | New converter: one slide per page with title, text boxes, lists, tables and images |
| PDF → Excel was not supported by the v2 converter | New converter: one worksheet per detected table |
| Excel/ODS → CSV exported only the first sheet | Exports one CSV per sheet |

## Files changed

All paths are under `backend/app/files/converters/` unless shown otherwise.

- `pdf_semantic.py` (new): heading and list detection, PDF → PowerPoint
- `engines/pdftables.py` (new): PDF tables → Excel
- `engines/pdf2docx.py`: adds headings and lists, adds the slide engine
- `engines/libreoffice.py`: multi-sheet CSV export
- `engines/__init__.py`, `registry.py`, `routes_table.py`: register the new routes
- `documents.py`, `service.py`: update the older conversion path
- `frontend/app.js`: offers PPTX as a target for PDF
- `backend/requirements-converter.txt`: adds `pdfplumber` and `openpyxl`

## Install

Run from the repository root:

```bash
# Only if you applied the first patch (converter-fix.patch)
git apply -R converter-fix.patch

git apply --check converter-fix-v2.patch
git apply converter-fix-v2.patch
pip install -r backend/requirements.txt
pip install -r backend/requirements-converter.txt
```

System packages (Debian/Ubuntu):

```bash
sudo apt-get install -y libreoffice-writer libreoffice-impress libreoffice-calc \
  pandoc poppler-utils ffmpeg fonts-liberation fonts-crosextra-carlito \
  fonts-crosextra-caladea fonts-noto-core fonts-noto-cjk
```

Restart the backend after installing.

## Verify

1. Run `python -c "import pdf2docx, pdfplumber, openpyxl"`. It should print no error.
2. Convert a PDF with headings, bullets and a table to DOCX. In Word, check that the Navigation pane lists the headings.
3. Convert the same PDF to PPTX and check that the text and table cells are editable.
4. Convert a two-sheet workbook to CSV and check that you get both sheets.

## What was tested

The conversions were run on small generated sample files. The web UI, the HTTP download, scanned PDFs, multi-column layouts and large documents were not tested.

## Known limitations

- Headings are guessed from font size. A bold heading at body size stays normal text.
- Nested list levels are not reconstructed.
- Slides do not keep table colours and borders or vector graphics. Complex layouts may overlap.
- PDF → Excel exports only detected tables, as text. Borderless tables may be missed.
- Scanned PDFs need OCR first.
- Missing fonts can change line breaks and page layout.

## Undo

```bash
git apply -R converter-fix-v2.patch
```

## Problems to fix for mobile UI

Mobile chat header is cramped. With four buttons, the name wraps to two lines and the status text is cut off. This comes from my CSS.
Composer text sits low on mobile. The "Write a message" placeholder is lower than the icons next to it.
Debug script in the repo. tmp/verify_ui.py is committed with your local path (C:\Users\afjal\...) and hard-coded test logins. Delete it or add tmp/ to .gitignore.

I tested this CSS on your version, and it fixes both mobile problems. The search button is hidden on mobile, but search is still available from the chat menu. Add it at the end of styles.css:

css
@media (max-width: 768px) {
  .chat-header, .chat-header-left { gap: 8px; }
  .chat-header-info h3 { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .chat-actions { gap: 6px; }
  .chat-actions .icon-btn[title="Search Messages"] { display: none; }
}
.message-input-wrapper textarea { height: 42px; line-height: 26px; padding: 8px; }