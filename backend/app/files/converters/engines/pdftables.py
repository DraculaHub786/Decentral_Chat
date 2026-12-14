"""PDF tables -> XLSX. One worksheet per detected table."""
import asyncio

from ..verify import verify_output
from .base import BaseEngine, EngineFailed, EngineOutput


class PdfTablesEngine(BaseEngine):
    """Extracts tables only; text outside tables is not exported."""

    name = "pdftables"
    binaries = ()

    def require(self) -> str:
        try:
            import openpyxl  # noqa: F401
            import pdfplumber  # noqa: F401
        except ImportError as err:
            raise EngineFailed(f"Missing Python package: {err.name}") from err
        return self.name

    async def run(self, source, target_ext, dest, options):
        self.require()

        def _convert():
            import openpyxl
            import pdfplumber

            book = openpyxl.Workbook()
            book.remove(book.active)
            with pdfplumber.open(str(source)) as pdf:
                for number, page in enumerate(pdf.pages, 1):
                    for index, table in enumerate(page.extract_tables(), 1):
                        sheet = book.create_sheet(f"p{number}_t{index}")
                        for row_no, row in enumerate(table, 1):
                            for col_no, value in enumerate(row, 1):
                                if value is None:
                                    continue
                                cell = sheet.cell(row_no, col_no, value)
                                # Keep PDF text as text, never as a formula.
                                cell.data_type = "s"
            if not book.sheetnames:
                raise EngineFailed("No tables were found in this PDF")
            book.save(str(dest))

        try:
            await asyncio.to_thread(_convert)
        except EngineFailed:
            raise
        except Exception as err:
            raise EngineFailed(f"Table extraction failed: {err}") from err

        output = EngineOutput(files=[dest], engine=self.name,
                              metrics=verify_output(dest, "xlsx"))
        output.warnings.append(
            "Only tables were exported, as text. Check them against the PDF.")
        return output
