Upgrading from 0.5.5 or earlier? Create and verify a backup before installing 0.5.7. Opening a supported v2 database upgrades it to schema v3. Older versions through 0.5.5 cannot open it.

As owner, choose “Back up now”, then “Restore from file…” and select the new backup. Run “Test recover”. Wait for “Backup verified”, then choose “Cancel”. Keep the backup and its password safe and separate. If verification fails, do not upgrade.

Fixed in 0.5.7: After a successful “Test recover”, the backup panel refreshes the last test time and verification status. You do not need to apply recovery or replace your shop data.
