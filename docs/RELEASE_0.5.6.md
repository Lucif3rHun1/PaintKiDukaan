Before upgrading to 0.5.6, create and verify a backup. The first time 0.5.6 opens your database, it upgrades it to schema v3. Version 0.5.5 cannot open that database.

1. Finish entering transactions. Sign in as owner and select “Back up now”.
2. Choose “Restore from file…”, select the new backup and run “Test recover”. Wait for “Backup verified”, then choose “Cancel”. Do not apply recovery.
3. Keep the backup and its password safe and separate. If verification fails, do not upgrade.

Changes:

- Recover interrupted payment confirmations without recording the same payment twice.
- Reuse the last negotiated rate for the same customer and item variation.
- Record fractional lengths to the nearest millimetre on purchases and sales.
- Owners can check for accounting and stock discrepancies in the Outstanding report.

Physical receipt printers, label printers and barcode scanners were not verified for this release.
