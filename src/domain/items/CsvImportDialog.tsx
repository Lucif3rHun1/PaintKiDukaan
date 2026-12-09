import { ITEM_IMPORT_COLUMNS, ITEM_IMPORT_DESCRIPTION, SpreadsheetImportDialog } from "../../components/SpreadsheetImportDialog";
import { importItemsCsv } from "./api";

interface Props {
  open: boolean;
  onClose: () => void;
  onImported: () => void;
}

export function CsvImportDialog({ open, onClose, onImported }: Props) {
  return (
    <SpreadsheetImportDialog
      open={open}
      onClose={onClose}
      onImported={onImported}
      title="Import Variations from Spreadsheet"
      description={ITEM_IMPORT_DESCRIPTION}
      columns={ITEM_IMPORT_COLUMNS}
      templateFilename="variations-template"
      importApi={importItemsCsv}
    />
  );
}
