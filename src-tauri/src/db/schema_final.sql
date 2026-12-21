-- =====================================================================
-- PaintKiDukaan Master — canonical final schema
-- =====================================================================
-- THIS IS the single source of truth for a fresh database, and the only
-- schema the binary embeds.  Every table, index, and seed row that any Rust
-- command expects lives here.
--
-- Applied in full only to new databases. A validated v2 database adopts
-- just the receipt table and schema metadata, never the seed data.
-- =====================================================================
--
-- Design axioms (locked in the schema redesign grilling sessions):
--   * Soft-delete only — every entity has is_active. FKs use ON DELETE
--     NO ACTION (the default) so historical transactions keep their
--     references valid forever.
--   * Money totals use integer paise; authoritative rates use integer milli-paise.
--   * Timestamps are INTEGER epoch milliseconds UTC. Calendar days are TEXT.
--   * Audit columns (created_by/updated_by) are nullable; NULL means
--     "system row" (wizard, migration, seed).
--   * Polymorphic references (stock_movements.ref_kind/ref_id,
--     alerts.entity_kind/entity_id) are by convention, not FK.
--   * Every index has a comment naming the query it serves.
-- =====================================================================

PRAGMA foreign_keys = ON;
PRAGMA recursive_triggers = ON;
PRAGMA user_version = 3;

CREATE TABLE _schema_meta (
  schema_id                   TEXT    NOT NULL PRIMARY KEY,
  applied_at                  INTEGER NOT NULL,
  created_app_version         TEXT,
  last_compatible_app_version TEXT
);
INSERT INTO _schema_meta (schema_id, applied_at)
VALUES ('schema_final/v3', CAST(strftime('%s','now') AS INTEGER) * 1000);

-- =====================================================================
-- SECTION A — Identity & access
-- =====================================================================

-- A1. Users (owners + cashiers + stockers)
CREATE TABLE users (
  id              INTEGER PRIMARY KEY AUTOINCREMENT,
  name            TEXT    NOT NULL,
  role            TEXT    NOT NULL CHECK(role IN ('owner','cashier','stocker')),
  pin_salt        BLOB    NOT NULL,
  pin_verifier    BLOB    NOT NULL,
  pin_length      INTEGER NOT NULL DEFAULT 6,
  failed_attempts INTEGER NOT NULL DEFAULT 0,
  locked_until    INTEGER,                        -- epoch ms; NULL = not locked
  is_active       INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at      INTEGER NOT NULL,
  updated_at      INTEGER NOT NULL,
  created_by      INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by      INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- serves: "list active cashiers for shift handover dropdown"
CREATE INDEX idx_users_role_active ON users(role) WHERE is_active = 1;

-- serves: "user picker" / "settings → user management list"
-- name is COLLATE NOCASE so search "smith" matches "Smith" (ASCII only; no ICU)
CREATE INDEX idx_users_is_active_name ON users(is_active, name COLLATE NOCASE);

-- A2. Lockouts (audit log of past lockout events)
CREATE TABLE lockouts (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  user_id      INTEGER NOT NULL REFERENCES users(id) ON DELETE NO ACTION,
  locked_until INTEGER NOT NULL,                  -- epoch ms
  reason       TEXT,
  created_at   INTEGER NOT NULL
);

-- serves: "show lockout history for this user"
CREATE INDEX idx_lockouts_user_id ON lockouts(user_id);

-- A3. Devices (workstations/registers)
CREATE TABLE devices (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  name         TEXT    NOT NULL COLLATE NOCASE UNIQUE,
  last_seen_at INTEGER,                           -- epoch ms; NULL = never
  is_active    INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL,
  created_by   INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by   INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- serves: "device dropdown / active register list"
CREATE INDEX idx_devices_is_active_name ON devices(is_active, name COLLATE NOCASE);

-- A4. Settings (singleton row, id = 1)
CREATE TABLE settings (
  id                       INTEGER PRIMARY KEY CHECK(id = 1),
  shop_name                TEXT    NOT NULL DEFAULT 'My Shop',
  address                  TEXT,
  phone                    TEXT,
  currency_code            TEXT    NOT NULL DEFAULT 'INR',
  currency_symbol          TEXT    NOT NULL DEFAULT '₹',
  currency_decimal_places  INTEGER NOT NULL DEFAULT 2,
  label_size               TEXT,
  failed_attempts_lockout  INTEGER NOT NULL DEFAULT 5,
  alerts_retention_days    INTEGER NOT NULL DEFAULT 30,
  last_backup_unix_ms      INTEGER,
  backup_interval_hours    INTEGER NOT NULL DEFAULT 6,
  backup_retention_count   INTEGER NOT NULL DEFAULT 7,
  gstin                    TEXT,
  created_at               INTEGER NOT NULL,
  updated_at               INTEGER NOT NULL,
  created_by               INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by               INTEGER REFERENCES users(id) ON DELETE NO ACTION
);
-- (default_location_id intentionally absent — locations.is_default is the
--  single source of truth, enforced by uniq_one_default_location below.)

-- A5. Generic key/value settings (settings without a dedicated column)
-- The key is the setting name; the value is the JSON encoding of the stored
-- value, so strings, numbers, booleans and objects all survive a restart.
CREATE TABLE kv_settings (
  setting_key TEXT PRIMARY KEY,
  value       TEXT NOT NULL,
  updated_at  INTEGER NOT NULL
);

-- A6. Permanent posting receipts. Db also uses this exact DDL for v2 adoption.
CREATE TABLE command_idempotency (
  request_id   TEXT NOT NULL PRIMARY KEY CHECK(
    length(request_id) = 36 AND request_id GLOB '????????-????-????-????-????????????'
    AND length(replace(request_id, '-', '')) = 32 AND request_id NOT GLOB '*[^0-9a-f-]*'
    AND request_id <> '00000000-0000-0000-0000-000000000000'
  ),
  actor_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE NO ACTION CHECK(actor_id > 0),
  command      TEXT NOT NULL CHECK(length(command) BETWEEN 1 AND 128),
  payload_hash BLOB NOT NULL CHECK(length(payload_hash) = 32),
  result_json  TEXT NOT NULL CHECK(json_valid(result_json))
) STRICT, WITHOUT ROWID;

-- =====================================================================
-- SECTION B — Locations & topology
-- =====================================================================

-- B1. Locations (Shop, Godown, etc.)
CREATE TABLE locations (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  name       TEXT    NOT NULL,
  zone       TEXT,
  is_default INTEGER NOT NULL DEFAULT 0 CHECK(is_default IN (0,1)),
  is_active  INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  created_by INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- serves: "location dropdown"
CREATE INDEX idx_locations_is_active_name ON locations(is_active, name COLLATE NOCASE);

-- DB invariant: at most one location has is_default = 1
CREATE UNIQUE INDEX uniq_one_default_location ON locations(is_default) WHERE is_default = 1;

-- B2. Sub-locations (racks / bins within a location)
CREATE TABLE sub_locations (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  location_id INTEGER NOT NULL REFERENCES locations(id) ON DELETE NO ACTION,
  name        TEXT    NOT NULL COLLATE NOCASE,
  position    TEXT,
  is_active   INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL,
  created_by  INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by  INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  UNIQUE(location_id, name COLLATE NOCASE)
);

-- serves: "list sublocations at this Shop"
CREATE INDEX idx_sub_locations_location_active ON sub_locations(location_id) WHERE is_active = 1;

-- B3. Unified units registry. Packaging has no global conversion.
CREATE TABLE units (
  id                    INTEGER PRIMARY KEY AUTOINCREMENT,
  code                  TEXT    NOT NULL UNIQUE,
  label                 TEXT    NOT NULL,
  dimension_class       TEXT    NOT NULL CHECK(dimension_class IN ('length','area','volume','mass','count')),
  base_code             TEXT,
  factor_to_base        REAL    CHECK(factor_to_base IS NULL OR (factor_to_base > 0 AND factor_to_base <= 1.7976931348623157e308)),
  quantity_precision    INTEGER NOT NULL DEFAULT 0 CHECK(quantity_precision IN (0,3)),
  is_sellable           INTEGER NOT NULL DEFAULT 1 CHECK(is_sellable IN (0,1)),
  is_purchase_packaging INTEGER NOT NULL DEFAULT 0 CHECK(is_purchase_packaging IN (0,1)),
  is_preset             INTEGER NOT NULL DEFAULT 0 CHECK(is_preset IN (0,1)),
  is_active             INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at            INTEGER NOT NULL,
  updated_at            INTEGER NOT NULL,
  created_by            INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by            INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  UNIQUE(code, dimension_class),
  FOREIGN KEY (base_code, dimension_class) REFERENCES units(code, dimension_class) ON DELETE RESTRICT,
  CHECK(is_purchase_packaging = 0 OR (dimension_class = 'count' AND base_code IS NULL
        AND factor_to_base IS NULL AND is_sellable = 0)),
  CHECK(is_purchase_packaging = 1 OR (base_code IS NOT NULL AND factor_to_base IS NOT NULL)),
  CHECK(base_code IS NOT code OR factor_to_base = 1)
);

-- serves: active units in a dimension picker
CREATE INDEX idx_units_class ON units(dimension_class) WHERE is_active = 1;

-- B4. Editable suggestions for catalog and inward entry.
CREATE TABLE unit_presets (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  kind        TEXT    NOT NULL CHECK(kind IN ('sheet_size','thickness','paint_pack','carton')),
  code        TEXT    NOT NULL UNIQUE,
  label       TEXT    NOT NULL,
  dim_length  REAL    CHECK(dim_length > 0),
  dim_width   REAL    CHECK(dim_width > 0),
  dim_unit_id INTEGER REFERENCES units(id) ON DELETE NO ACTION,
  value       REAL    CHECK(value > 0),
  sort_order  INTEGER NOT NULL DEFAULT 0,
  is_active   INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL,
  created_by  INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by  INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- Reject bases that are themselves packaging or converted units.
CREATE TRIGGER units_base_bi
BEFORE INSERT ON units
WHEN NEW.base_code IS NOT NULL AND NEW.base_code <> NEW.code
BEGIN
  SELECT RAISE(ABORT, 'unit must reference a base unit')
   WHERE NOT EXISTS (
     SELECT 1 FROM units WHERE code = NEW.base_code AND base_code = code
   );
END;

CREATE TRIGGER units_base_bu
BEFORE UPDATE OF code, base_code, dimension_class ON units
WHEN NEW.base_code IS NOT NEW.code
BEGIN
  SELECT RAISE(ABORT, 'unit must reference a base unit')
   WHERE (NEW.base_code IS NOT NULL AND NOT EXISTS (
     SELECT 1 FROM units WHERE code = NEW.base_code AND base_code = code
   )) OR EXISTS (SELECT 1 FROM units WHERE id <> OLD.id AND base_code = OLD.code);
END;

CREATE TRIGGER units_preset_bu
BEFORE UPDATE OF code, label, is_preset ON units
WHEN OLD.is_preset = 1 AND (NEW.code <> OLD.code OR NEW.label <> OLD.label OR NEW.is_preset <> OLD.is_preset)
BEGIN
  SELECT RAISE(ABORT, 'preset units cannot be renamed');
END;

CREATE TRIGGER units_preset_bd
BEFORE DELETE ON units
WHEN OLD.is_preset = 1
BEGIN
  SELECT RAISE(ABORT, 'preset units cannot be deleted');
END;

-- B5. Item categories (managed in Settings → Catalog)
CREATE TABLE categories (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  name       TEXT    NOT NULL COLLATE NOCASE UNIQUE,
  is_active  INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

-- =====================================================================
-- SECTION C — Parties
-- =====================================================================

-- C1. Customer types (lookup)
CREATE TABLE customer_types (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  name       TEXT    NOT NULL COLLATE NOCASE,
  is_active  INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  created_by INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- unique-while-active so you can re-add a deactivated type later
CREATE UNIQUE INDEX uniq_customer_types_active_name ON customer_types(name COLLATE NOCASE) WHERE is_active = 1;

-- C2. Customers
-- NOTE: email/address columns were removed in M009 — Rust code never
-- reads or writes them.  The flattened shape matches the backend struct.
-- created_at/updated_at are TEXT with DEFAULT because the production
-- INSERT in commands/customers.rs never supplies them explicitly.
CREATE TABLE customers (
  id                   INTEGER PRIMARY KEY AUTOINCREMENT,
  name                 TEXT    NOT NULL,
  phone                TEXT,
  customer_type_id     INTEGER REFERENCES customer_types(id) ON DELETE NO ACTION,
  is_flagged           INTEGER NOT NULL DEFAULT 0 CHECK(is_flagged IN (0,1)),
  opening_balance_paise INTEGER NOT NULL DEFAULT 0 CHECK(opening_balance_paise >= 0),
  notes                TEXT,
  is_active            INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at           INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER) * 1000),
  updated_at           INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER) * 1000),
  created_by           INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by           INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- serves: "customer picker / search"
CREATE INDEX idx_customers_is_active_name ON customers(is_active, name COLLATE NOCASE);

-- serves: "lookup by phone at billing time"
CREATE UNIQUE INDEX idx_customers_phone ON customers(phone) WHERE phone IS NOT NULL AND is_active = 1;

-- C3. Vendors
CREATE TABLE vendors (
  id                   INTEGER PRIMARY KEY AUTOINCREMENT,
  name                 TEXT    NOT NULL,
  phone                TEXT,
  email                TEXT,
  address              TEXT,
  contact_person       TEXT,
  opening_balance_paise INTEGER NOT NULL DEFAULT 0 CHECK(opening_balance_paise >= 0),
  is_active            INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at           INTEGER NOT NULL,
  updated_at           INTEGER NOT NULL,
  notes                TEXT,
  created_by           INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by           INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- serves: "vendor picker / search"
CREATE INDEX idx_vendors_is_active_name ON vendors(is_active, name COLLATE NOCASE);

-- serves: "lookup vendor by phone"
CREATE INDEX idx_vendors_phone ON vendors(phone) WHERE phone IS NOT NULL AND is_active = 1;

CREATE TABLE vendor_inward_prefs (
  vendor_id   INTEGER PRIMARY KEY REFERENCES vendors(id) ON DELETE CASCADE,
  entry_mode  TEXT NOT NULL DEFAULT 'pieces' CHECK(entry_mode IN ('pieces','sqft','dimensions')),
  dim_unit_id INTEGER REFERENCES units(id) ON DELETE NO ACTION,
  updated_at  INTEGER NOT NULL,
  updated_by  INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- =====================================================================
-- SECTION D — Catalog
-- =====================================================================

-- D1. Brands
CREATE TABLE brands (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  name       TEXT    NOT NULL COLLATE NOCASE,
  prefix     TEXT,                                 -- barcode prefix (e.g. "APA" for APACE)
  is_active  INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  created_by INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- unique-while-active
CREATE UNIQUE INDEX uniq_brands_active_name ON brands(name COLLATE NOCASE) WHERE is_active = 1;

-- D2. Per-brand barcode sequence (UPDATE...RETURNING for atomic mint)
CREATE TABLE brand_sequences (
  brand_id INTEGER PRIMARY KEY REFERENCES brands(id) ON DELETE NO ACTION,
  prefix   TEXT    NOT NULL,
  next_seq INTEGER NOT NULL DEFAULT 1 CHECK(next_seq >= 1),
  padding  INTEGER NOT NULL DEFAULT 4 CHECK(padding BETWEEN 1 AND 12),
  updated_at INTEGER NOT NULL
);

-- D3. Global sequences (sku, sale_number, ...)
CREATE TABLE sequences (
  name  TEXT    PRIMARY KEY,
  value INTEGER NOT NULL DEFAULT 1 CHECK(value >= 1)
);

-- D4. Groups, axes and variations. The group owns product identity and units.
CREATE TABLE item_groups (
  id                INTEGER PRIMARY KEY AUTOINCREMENT,
  name              TEXT    NOT NULL COLLATE NOCASE,
  brand_id          INTEGER REFERENCES brands(id) ON DELETE NO ACTION,
  category_id       INTEGER REFERENCES categories(id) ON DELETE NO ACTION,
  stock_unit_id     INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  sell_unit_id      INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  price_basis       TEXT    NOT NULL CHECK(price_basis IN ('per_unit','sqft','metre','kg')),
  whole_units_only  INTEGER NOT NULL DEFAULT 0 CHECK(whole_units_only IN (0,1)),
  retail_rate_milli INTEGER CHECK(retail_rate_milli IS NULL OR (typeof(retail_rate_milli) = 'integer' AND retail_rate_milli >= 0)),
  cost_rate_milli   INTEGER CHECK(cost_rate_milli IS NULL OR (typeof(cost_rate_milli) = 'integer' AND cost_rate_milli >= 0)),
  is_active         INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at        INTEGER NOT NULL,
  updated_at        INTEGER NOT NULL,
  created_by        INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by        INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

CREATE INDEX idx_item_groups_active ON item_groups(is_active, name);
CREATE INDEX idx_item_groups_brand ON item_groups(brand_id);
CREATE INDEX idx_item_groups_category ON item_groups(category_id);

CREATE TABLE item_group_axes (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  group_id   INTEGER NOT NULL REFERENCES item_groups(id) ON DELETE CASCADE,
  position   INTEGER NOT NULL CHECK(position BETWEEN 1 AND 3),
  name       TEXT    NOT NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  created_by INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  UNIQUE(group_id, position)
);

CREATE TABLE item_group_axis_values (
  id                INTEGER PRIMARY KEY AUTOINCREMENT,
  axis_id           INTEGER NOT NULL REFERENCES item_group_axes(id) ON DELETE CASCADE,
  value             TEXT    NOT NULL,
  position          INTEGER NOT NULL DEFAULT 0,
  retail_rate_milli INTEGER CHECK(retail_rate_milli IS NULL OR (typeof(retail_rate_milli) = 'integer' AND retail_rate_milli >= 0)),
  created_at        INTEGER NOT NULL,
  updated_at        INTEGER NOT NULL,
  created_by        INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by        INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  UNIQUE(axis_id, value),
  UNIQUE(axis_id, id)
);

CREATE INDEX idx_item_axis_rates ON item_group_axis_values(axis_id) WHERE retail_rate_milli IS NOT NULL;

CREATE TRIGGER item_axis_values_price_bi
BEFORE INSERT ON item_group_axis_values
WHEN NEW.retail_rate_milli IS NOT NULL
BEGIN
  SELECT RAISE(ABORT, 'only one axis may carry retail rates per group')
   WHERE EXISTS (
     SELECT 1 FROM item_group_axes a JOIN item_group_axis_values v ON v.axis_id = a.id
     WHERE a.group_id = (SELECT group_id FROM item_group_axes WHERE id = NEW.axis_id)
       AND a.id <> NEW.axis_id AND v.retail_rate_milli IS NOT NULL
   );
END;

CREATE TRIGGER item_axis_values_price_bu
BEFORE UPDATE OF axis_id, retail_rate_milli ON item_group_axis_values
WHEN NEW.retail_rate_milli IS NOT NULL
BEGIN
  SELECT RAISE(ABORT, 'only one axis may carry retail rates per group')
   WHERE EXISTS (
     SELECT 1 FROM item_group_axes a JOIN item_group_axis_values v ON v.axis_id = a.id
     WHERE a.group_id = (SELECT group_id FROM item_group_axes WHERE id = NEW.axis_id)
       AND a.id <> NEW.axis_id AND v.id <> OLD.id AND v.retail_rate_milli IS NOT NULL
   );
END;

CREATE TRIGGER item_group_axes_group_bu
BEFORE UPDATE OF group_id ON item_group_axes
WHEN NEW.group_id <> OLD.group_id
BEGIN
  SELECT RAISE(ABORT, 'axes cannot move between groups');
END;

CREATE TABLE items (
  id                         INTEGER PRIMARY KEY AUTOINCREMENT,
  group_id                   INTEGER NOT NULL REFERENCES item_groups(id) ON DELETE RESTRICT,
  sku_code                   TEXT    NOT NULL UNIQUE,
  barcode                    TEXT,
  variation_label            TEXT    NOT NULL,
  -- The writer orders [axis_id, axis_value_id] pairs by axis position.
  combination_key            TEXT    NOT NULL CHECK(CASE WHEN json_valid(combination_key)
    THEN json_type(combination_key) = 'array' AND combination_key = json(combination_key) ELSE 0 END),
  is_default_variation       INTEGER NOT NULL DEFAULT 0 CHECK(is_default_variation IN (0,1)),
  is_unpriced                INTEGER NOT NULL DEFAULT 0 CHECK(is_unpriced IN (0,1)),
  dim_length                 REAL CHECK(dim_length > 0),
  dim_width                  REAL CHECK(dim_width > 0),
  dim_unit_id                INTEGER REFERENCES units(id) ON DELETE NO ACTION,
  measure                    REAL CHECK(measure > 0 AND measure = round(measure, 3)),
  retail_rate_override_milli INTEGER CHECK(retail_rate_override_milli IS NULL OR (typeof(retail_rate_override_milli) = 'integer' AND retail_rate_override_milli >= 0)),
  cost_rate_override_milli   INTEGER CHECK(cost_rate_override_milli IS NULL OR (typeof(cost_rate_override_milli) = 'integer' AND cost_rate_override_milli >= 0)),
  retail_price_paise         INTEGER NOT NULL CHECK(retail_price_paise >= 0),
  cost_paise                 INTEGER NOT NULL CHECK(cost_paise >= 0),
  promo_price_paise          INTEGER CHECK(promo_price_paise >= 0),
  label_line1                TEXT,
  label_line2                TEXT,
  primary_location_id        INTEGER REFERENCES locations(id) ON DELETE NO ACTION,
  sub_location_id            INTEGER REFERENCES sub_locations(id) ON DELETE NO ACTION,
  position                   TEXT,
  min_stock                  REAL    NOT NULL DEFAULT 0 CHECK(min_stock >= 0),
  barcode_format             TEXT,
  is_active                  INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at                 INTEGER NOT NULL,
  updated_at                 INTEGER NOT NULL,
  created_by                 INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by                 INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  CHECK((dim_length IS NULL AND dim_width IS NULL AND dim_unit_id IS NULL)
     OR (dim_length IS NOT NULL AND dim_width IS NOT NULL AND dim_unit_id IS NOT NULL))
);

-- serves: "scan barcode at POS"
CREATE UNIQUE INDEX uniq_items_barcode ON items(barcode) WHERE barcode IS NOT NULL;
CREATE UNIQUE INDEX uniq_items_one_default ON items(group_id) WHERE is_default_variation = 1;
CREATE UNIQUE INDEX uniq_items_combination ON items(group_id, combination_key);

-- serves: "list items at this location"
CREATE INDEX idx_items_primary_location_id ON items(primary_location_id) WHERE is_active = 1;

-- serves: "fast partial barcode prefix match" (e.g. typeahead scan)
CREATE INDEX idx_items_is_active_barcode ON items(barcode) WHERE is_active = 1 AND barcode IS NOT NULL;

CREATE TABLE item_variation_values (
  item_id       INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
  axis_id       INTEGER NOT NULL REFERENCES item_group_axes(id) ON DELETE CASCADE,
  axis_value_id INTEGER NOT NULL,
  PRIMARY KEY(item_id, axis_id),
  FOREIGN KEY (axis_id, axis_value_id) REFERENCES item_group_axis_values(axis_id, id) ON DELETE CASCADE
);

CREATE TABLE item_group_templates (
  id               INTEGER PRIMARY KEY AUTOINCREMENT,
  code             TEXT    NOT NULL UNIQUE,
  name             TEXT    NOT NULL,
  stock_unit_id    INTEGER REFERENCES units(id) ON DELETE NO ACTION,
  sell_unit_id     INTEGER REFERENCES units(id) ON DELETE NO ACTION,
  price_basis      TEXT    NOT NULL DEFAULT 'per_unit' CHECK(price_basis IN ('per_unit','sqft','metre','kg')),
  whole_units_only INTEGER NOT NULL DEFAULT 0 CHECK(whole_units_only IN (0,1)),
  rate_placement   TEXT    NOT NULL DEFAULT 'group' CHECK(rate_placement IN ('group','axis','variation')),
  created_at       INTEGER NOT NULL,
  updated_at       INTEGER NOT NULL,
  created_by       INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by       INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

CREATE TABLE item_group_template_axes (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  template_id INTEGER NOT NULL REFERENCES item_group_templates(id) ON DELETE CASCADE,
  position    INTEGER NOT NULL CHECK(position BETWEEN 1 AND 3),
  name        TEXT    NOT NULL,
  preset_kind TEXT    CHECK(preset_kind IN ('sheet_size','thickness','paint_pack','carton')),
  UNIQUE(template_id, position)
);

CREATE TABLE item_purchase_packaging (
  id                    INTEGER PRIMARY KEY AUTOINCREMENT,
  item_id               INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
  purchase_unit_id      INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  basis_qty_per_package REAL    NOT NULL CHECK(basis_qty_per_package > 0),
  created_at            INTEGER NOT NULL,
  updated_at            INTEGER NOT NULL,
  UNIQUE(item_id, purchase_unit_id)
);

-- D5. Formulas (custom shade mixes sold on demand — base items move stock when with_base=1)
-- See ADR-011 (first-class entity) and ADR-012 (id_code as primary identifier).
CREATE TABLE formulas (
  id                  INTEGER PRIMARY KEY AUTOINCREMENT,
  id_code             TEXT    NOT NULL UNIQUE,
  name                TEXT,
  with_base           INTEGER NOT NULL DEFAULT 0 CHECK(with_base IN (0,1)),
  base_item_id        INTEGER REFERENCES items(id) ON DELETE SET NULL,
  retail_price_paise  INTEGER NOT NULL CHECK(retail_price_paise >= 0),
  is_active           INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at          INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER) * 1000),
  created_by          INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  CHECK(with_base = 0 OR base_item_id IS NOT NULL)
);

-- serves: "search by id_code prefix on POS search bar"
CREATE INDEX idx_formulas_id_code ON formulas(id_code);

-- serves: "formulas list with active/inactive filter"
CREATE INDEX idx_formulas_is_active ON formulas(is_active);

-- =====================================================================
-- SECTION E — Stock
-- =====================================================================

-- E1. Stock movement kinds (lookup; new kinds are INSERTs, never schema changes)
-- sign: -1=outbound, 0=adjustment/recount (no direction), 1=inbound
CREATE TABLE stock_movement_kinds (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  code       TEXT    NOT NULL UNIQUE,
  label      TEXT    NOT NULL,
  sign       INTEGER NOT NULL CHECK(sign IN (-1, 0, 1)),
  is_inbound INTEGER NOT NULL DEFAULT 0 CHECK(is_inbound IN (0,1))
);

-- E2. Stock movements (append-only ledger)
CREATE TABLE stock_movements (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  item_id      INTEGER NOT NULL REFERENCES items(id) ON DELETE NO ACTION,
  location_id  INTEGER NOT NULL REFERENCES locations(id) ON DELETE NO ACTION,
  kind_id      INTEGER NOT NULL REFERENCES stock_movement_kinds(id) ON DELETE NO ACTION,
  qty          REAL NOT NULL CHECK(qty <> 0),  -- sign comes from kinds, but we still ban 0
  basis_unit_id INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  ref_kind     TEXT    CHECK(ref_kind IN ('sale','purchase','return','adjustment') OR ref_kind IS NULL),
  ref_id       INTEGER,
  note         TEXT,
  created_at   INTEGER NOT NULL,
  created_by   INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- serves: "current stock at location" / "stock history for item"
CREATE INDEX idx_stock_movements_item_loc_created ON stock_movements(item_id, location_id, created_at DESC);

-- serves: "stock movement report for location"
CREATE INDEX idx_stock_movements_loc_created ON stock_movements(location_id, created_at DESC);

-- serves: "find the movement(s) behind this sale/purchase/return"
CREATE INDEX idx_stock_movements_ref ON stock_movements(ref_kind, ref_id) WHERE ref_id IS NOT NULL;

-- serves: "kind-based reports (all damages / all adjustments)"
CREATE INDEX idx_stock_movements_kind_id ON stock_movements(kind_id);

-- E3. Stock balances (hot read path; maintained by trigger)
CREATE TABLE stock_balances (
  item_id          INTEGER NOT NULL REFERENCES items(id) ON DELETE NO ACTION,
  location_id      INTEGER NOT NULL REFERENCES locations(id) ON DELETE NO ACTION,
  qty              REAL NOT NULL DEFAULT 0,
  last_movement_id INTEGER REFERENCES stock_movements(id) ON DELETE NO ACTION,
  updated_at       INTEGER NOT NULL,
  PRIMARY KEY (item_id, location_id)
);

-- serves: "list all balances for this item" (e.g. for stocker view)
CREATE INDEX idx_stock_balances_item ON stock_balances(item_id);

CREATE INDEX idx_stock_balances_item_qty ON stock_balances(item_id, qty);

-- E4. Trigger: refresh stock_balances on every stock_movements INSERT
CREATE TRIGGER stock_movements_ai
AFTER INSERT ON stock_movements
FOR EACH ROW
BEGIN
  INSERT INTO stock_balances (item_id, location_id, qty, last_movement_id, updated_at)
  VALUES (NEW.item_id, NEW.location_id, NEW.qty, NEW.id, NEW.created_at)
  ON CONFLICT(item_id, location_id) DO UPDATE SET
    qty            = stock_balances.qty + excluded.qty,
    last_movement_id = excluded.last_movement_id,
    updated_at     = excluded.updated_at;

  -- Inward moves remain possible when repairing a negative bin.
  SELECT RAISE(ABORT, 'stock would go negative at this location - recount the item before recording this movement')
   WHERE NEW.qty < 0
     AND (SELECT qty FROM stock_balances
           WHERE item_id = NEW.item_id AND location_id = NEW.location_id) < 0;
END;

-- Block UPDATE on the ledger
CREATE TRIGGER stock_movements_bu
BEFORE UPDATE ON stock_movements
BEGIN
  SELECT RAISE(ABORT, 'stock_movements is append-only; insert a corrective movement instead');
END;

-- Block DELETE on the ledger
CREATE TRIGGER stock_movements_bd
BEFORE DELETE ON stock_movements
BEGIN
  SELECT RAISE(ABORT, 'stock_movements is append-only');
END;

-- =====================================================================
-- SECTION F — Purchases
-- =====================================================================

-- F1. Purchase documents (header)
CREATE TABLE purchases (
  id              INTEGER PRIMARY KEY AUTOINCREMENT,
  purchase_number TEXT    NOT NULL UNIQUE,
  source_draft_id INTEGER UNIQUE,                 -- draft is consumed when receipt posts
  vendor_id       INTEGER REFERENCES vendors(id) ON DELETE NO ACTION,
  location_id     INTEGER NOT NULL REFERENCES locations(id) ON DELETE NO ACTION,
  subtotal_paise  INTEGER NOT NULL DEFAULT 0 CHECK(subtotal_paise >= 0),
  discount_paise  INTEGER NOT NULL DEFAULT 0 CHECK(discount_paise >= 0),
  tax_paise       INTEGER NOT NULL DEFAULT 0 CHECK(tax_paise >= 0),
  freight_paise   INTEGER NOT NULL DEFAULT 0 CHECK(freight_paise >= 0),
  total_paise     INTEGER NOT NULL DEFAULT 0 CHECK(total_paise >= 0),
  paid_paise      INTEGER NOT NULL DEFAULT 0 CHECK(paid_paise >= 0),
  balance_paise   INTEGER NOT NULL DEFAULT 0 CHECK(balance_paise >= 0),
  status          TEXT    NOT NULL DEFAULT 'received'
                    CHECK(status IN ('received','finalized','cancelled')),
  receipt_kind    TEXT    NOT NULL CHECK(receipt_kind IN ('purchase','free','opening')),
  received_at     INTEGER NOT NULL,
  finalized_at    INTEGER,
  voided_at       INTEGER,
  voided_by       INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  void_reason     TEXT,
  bill_number     TEXT,
  bill_date       INTEGER,                        -- epoch ms (vendor's invoice date)
  notes           TEXT,
  is_active       INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at      INTEGER NOT NULL,
  updated_at      INTEGER NOT NULL,
  created_by      INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by      INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  CHECK(status <> 'received' OR (finalized_at IS NULL AND subtotal_paise = 0
    AND discount_paise = 0 AND tax_paise = 0 AND freight_paise = 0 AND total_paise = 0
    AND paid_paise = 0 AND balance_paise = 0)),
  CHECK(status <> 'finalized' OR (finalized_at IS NOT NULL AND
    (receipt_kind <> 'purchase' OR (vendor_id IS NOT NULL AND total_paise > 0)))),
  CHECK(receipt_kind = 'purchase' OR (total_paise = 0 AND paid_paise = 0 AND balance_paise = 0)),
  CHECK(status <> 'cancelled' OR (paid_paise = 0 AND voided_at IS NOT NULL
    AND voided_by IS NOT NULL AND void_reason IS NOT NULL AND length(trim(void_reason)) > 0))
);

-- serves: "purchases by vendor, newest first"
CREATE INDEX idx_purchases_vendor_created ON purchases(vendor_id, created_at DESC);

-- serves: "purchases received at this location"
CREATE INDEX idx_purchases_location_created ON purchases(location_id, created_at DESC);

-- serves: physical receipts awaiting costs and finalized purchase reports
CREATE INDEX idx_purchases_status ON purchases(status) WHERE is_active = 1;

-- F2. Physical snapshot at receipt; only financial columns are completed later.
CREATE TABLE purchase_items (
  id                  INTEGER PRIMARY KEY AUTOINCREMENT,
  purchase_id         INTEGER NOT NULL REFERENCES purchases(id) ON DELETE RESTRICT,
  item_id             INTEGER NOT NULL REFERENCES items(id) ON DELETE RESTRICT,
  entered_qty         REAL    NOT NULL CHECK(entered_qty > 0),
  entered_unit_id     INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  entered_unit_code   TEXT    NOT NULL,
  entered_unit_label  TEXT    NOT NULL,
  basis_unit_id       INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  basis_unit_code     TEXT    NOT NULL,
  basis_unit_label    TEXT    NOT NULL,
  basis_qty           REAL    NOT NULL CHECK(basis_qty > 0),
  piece_qty           REAL    NOT NULL CHECK(piece_qty > 0),
  measure             REAL    CHECK(measure > 0 AND measure = round(measure, 3)),
  measure_unit_label  TEXT,
  cost_known          INTEGER NOT NULL DEFAULT 0 CHECK(cost_known IN (0,1)),
  cost_rate_milli     INTEGER CHECK(cost_rate_milli IS NULL OR (typeof(cost_rate_milli) = 'integer' AND cost_rate_milli >= 0)),
  cost_basis          TEXT    CHECK(cost_basis IN ('per_piece','per_basis')),
  rate_source         TEXT    CHECK(rate_source IN ('vendor','free','opening')),
  gross_paise         INTEGER CHECK(gross_paise >= 0),
  line_discount_paise INTEGER CHECK(line_discount_paise >= 0),
  tax_paise           INTEGER CHECK(tax_paise >= 0),
  net_paise           INTEGER CHECK(net_paise >= 0),
  created_at          INTEGER NOT NULL,
  created_by          INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  CHECK((cost_known = 0 AND cost_rate_milli IS NULL AND cost_basis IS NULL AND rate_source IS NULL
    AND gross_paise IS NULL AND line_discount_paise IS NULL AND tax_paise IS NULL AND net_paise IS NULL)
    OR (cost_known = 1 AND cost_rate_milli IS NOT NULL AND cost_basis IS NOT NULL AND rate_source IS NOT NULL
    AND gross_paise IS NOT NULL AND line_discount_paise IS NOT NULL AND tax_paise IS NOT NULL AND net_paise IS NOT NULL))
);

-- serves: "lines for this purchase"
CREATE INDEX idx_purchase_items_purchase_id ON purchase_items(purchase_id);

-- serves: "purchase history for this item"
CREATE INDEX idx_purchase_items_item_id ON purchase_items(item_id);

CREATE TRIGGER purchases_insert_received
BEFORE INSERT ON purchases
WHEN NEW.status <> 'received'
BEGIN
  SELECT RAISE(ABORT, 'record the physical receipt before completion or void');
END;

CREATE TRIGGER purchases_receipt_bu
BEFORE UPDATE OF id, receipt_kind, location_id, received_at ON purchases
WHEN NEW.id <> OLD.id OR NEW.receipt_kind <> OLD.receipt_kind
  OR NEW.location_id <> OLD.location_id OR NEW.received_at <> OLD.received_at
BEGIN
  SELECT RAISE(ABORT, 'physical receipt is immutable');
END;

CREATE TRIGGER purchases_finalize_bu
BEFORE UPDATE OF status ON purchases
WHEN NEW.status = 'finalized' AND OLD.status <> 'finalized'
BEGIN
  SELECT RAISE(ABORT, 'purchase completion requires a received bill with complete line costs')
   WHERE OLD.status <> 'received'
      OR NOT EXISTS (SELECT 1 FROM purchase_items WHERE purchase_id = OLD.id)
      OR EXISTS (
        SELECT 1 FROM purchase_items WHERE purchase_id = OLD.id AND (
          (NEW.receipt_kind = 'purchase' AND (cost_known = 0 OR rate_source <> 'vendor'))
          OR (NEW.receipt_kind = 'free' AND (cost_known = 0 OR rate_source <> 'free'
            OR cost_rate_milli <> 0 OR gross_paise <> 0 OR line_discount_paise <> 0
            OR tax_paise <> 0 OR net_paise <> 0))
          OR (NEW.receipt_kind = 'opening' AND cost_known = 1 AND rate_source <> 'opening')
        )
      );
END;

CREATE TRIGGER purchases_updated_status_bu
BEFORE UPDATE OF status ON purchases
WHEN (NEW.status = 'received' AND OLD.status <> 'received')
  OR (OLD.status = 'cancelled' AND NEW.status <> OLD.status)
BEGIN
  SELECT RAISE(ABORT, 'a completed or cancelled purchase cannot reopen');
END;

CREATE TRIGGER purchases_completed_economics_bu
BEFORE UPDATE OF finalized_at, vendor_id, subtotal_paise, discount_paise, tax_paise, freight_paise, total_paise
ON purchases
WHEN OLD.status <> 'received'
  AND (NEW.finalized_at IS NOT OLD.finalized_at OR NEW.vendor_id IS NOT OLD.vendor_id
    OR NEW.subtotal_paise <> OLD.subtotal_paise OR NEW.discount_paise <> OLD.discount_paise
    OR NEW.tax_paise <> OLD.tax_paise OR NEW.freight_paise <> OLD.freight_paise
    OR NEW.total_paise <> OLD.total_paise)
BEGIN
  SELECT RAISE(ABORT, 'completed purchase economics are immutable');
END;

CREATE TRIGGER purchase_items_received_bi
BEFORE INSERT ON purchase_items
WHEN (SELECT status FROM purchases WHERE id = NEW.purchase_id) <> 'received'
BEGIN
  SELECT RAISE(ABORT, 'physical receipt is already complete');
END;

CREATE TRIGGER purchase_items_physical_bu
BEFORE UPDATE OF id, purchase_id, item_id, entered_qty, entered_unit_id, entered_unit_code,
  entered_unit_label, basis_unit_id, basis_unit_code, basis_unit_label, basis_qty, piece_qty,
  measure, measure_unit_label, created_at, created_by ON purchase_items
BEGIN
  SELECT RAISE(ABORT, 'physical receipt lines are immutable');
END;

CREATE TRIGGER purchase_items_completed_bu
BEFORE UPDATE ON purchase_items
WHEN (SELECT status FROM purchases WHERE id = OLD.purchase_id) <> 'received'
BEGIN
  SELECT RAISE(ABORT, 'completed purchase lines are immutable');
END;

CREATE TRIGGER purchase_items_bd
BEFORE DELETE ON purchase_items
BEGIN
  SELECT RAISE(ABORT, 'receipt lines are immutable; void the purchase instead');
END;

CREATE TABLE purchase_header_history (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  purchase_id INTEGER NOT NULL REFERENCES purchases(id) ON DELETE RESTRICT,
  field       TEXT    NOT NULL CHECK(field IN ('bill_number','bill_date','notes')),
  old_value   TEXT,
  new_value   TEXT,
  edited_by   INTEGER NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  edited_at   INTEGER NOT NULL
);

CREATE INDEX idx_purchase_header_history_purchase ON purchase_header_history(purchase_id);

-- F3. Vendor payments (settlements against purchases)
CREATE TABLE vendor_payments (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  vendor_id    INTEGER NOT NULL REFERENCES vendors(id) ON DELETE NO ACTION,
  purchase_id  INTEGER REFERENCES purchases(id) ON DELETE NO ACTION,
  mode         TEXT    NOT NULL,
  amount_paise INTEGER NOT NULL CHECK(amount_paise > 0),
  reference    TEXT,
  note         TEXT,
  created_at   INTEGER NOT NULL,
  created_by   INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  reversed_at  INTEGER,
  reversed_by  INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  reversal_reason TEXT,
  CHECK((reversed_at IS NULL AND reversed_by IS NULL AND reversal_reason IS NULL)
     OR (reversed_at IS NOT NULL AND reversed_by IS NOT NULL AND reversal_reason IS NOT NULL
         AND length(trim(reversal_reason)) > 0))
);

-- serves: "vendor ledger"
CREATE INDEX idx_vendor_payments_vendor_created ON vendor_payments(vendor_id, created_at DESC);

-- serves: "settlements for this purchase"
CREATE INDEX idx_vendor_payments_purchase_id ON vendor_payments(purchase_id) WHERE purchase_id IS NOT NULL;

CREATE TRIGGER purchases_paid_void_bu
BEFORE UPDATE OF status ON purchases
WHEN NEW.status = 'cancelled' AND OLD.status <> 'cancelled'
BEGIN
  SELECT RAISE(ABORT, 'reverse purchase payments before voiding')
   WHERE OLD.paid_paise <> 0 OR EXISTS (
     SELECT 1 FROM vendor_payments WHERE purchase_id = OLD.id AND reversed_at IS NULL
   );
END;

-- =====================================================================
-- SECTION G — Sales
-- =====================================================================

-- G1. A posted sale seals its header and lines. Held bills, quotations and
-- provisional fbills remain editable.
CREATE TABLE sales (
  id                 INTEGER PRIMARY KEY AUTOINCREMENT,
  no                 TEXT    NOT NULL UNIQUE,
  customer_id        INTEGER REFERENCES customers(id) ON DELETE NO ACTION,
  date               TEXT    NOT NULL DEFAULT '',
  status             TEXT    NOT NULL DEFAULT 'quotation'
                       CHECK(status IN ('quotation','final','fbill','held')),
  subtotal           INTEGER NOT NULL DEFAULT 0 CHECK(subtotal >= 0),
  bill_discount      INTEGER NOT NULL DEFAULT 0 CHECK(bill_discount >= 0),
  total              INTEGER NOT NULL DEFAULT 0 CHECK(total >= 0),
  paid_amount        INTEGER NOT NULL DEFAULT 0 CHECK(paid_amount >= 0),
  payment_modes_json TEXT    NOT NULL DEFAULT '[]',
  validity_days      INTEGER,
  converted_from_id  INTEGER REFERENCES sales(id) ON DELETE NO ACTION,
  user_id            INTEGER NOT NULL REFERENCES users(id) ON DELETE NO ACTION,
  created_at         INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER) * 1000),
  updated_at         INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER) * 1000),
  created_by         INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by         INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- serves: "sales by cashier, newest first"
CREATE INDEX idx_sales_user_created ON sales(user_id, created_at DESC);

-- serves: "sales for this customer"
CREATE INDEX idx_sales_customer_created ON sales(customer_id, created_at DESC) WHERE customer_id IS NOT NULL;

-- serves: "open / voided / final filter"
CREATE INDEX idx_sales_status ON sales(status);

-- serves: "all quotations / invoices, newest first"
CREATE INDEX idx_sales_kind_created ON sales(status, created_at DESC);

-- G2. A sale line stores its entered quantity, conversion, rate and money snapshots.
CREATE TABLE sale_items (
  id                  INTEGER PRIMARY KEY AUTOINCREMENT,
  sale_id             INTEGER NOT NULL REFERENCES sales(id) ON DELETE NO ACTION,
  kind                TEXT    NOT NULL DEFAULT 'item' CHECK(kind IN ('item','formula')),
  item_id             INTEGER REFERENCES items(id) ON DELETE NO ACTION,
  formula_id          INTEGER REFERENCES formulas(id) ON DELETE NO ACTION,
  display_name        TEXT,
  entered_qty         REAL    NOT NULL CHECK(entered_qty > 0),
  entered_unit_id     INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  entered_unit_code   TEXT    NOT NULL,
  entered_unit_label  TEXT    NOT NULL,
  basis_unit_id       INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  basis_unit_code     TEXT    NOT NULL,
  basis_unit_label    TEXT    NOT NULL,
  basis_qty           REAL    NOT NULL CHECK(basis_qty > 0),
  piece_qty           REAL    NOT NULL CHECK(piece_qty > 0),
  measure             REAL    CHECK(measure > 0 AND measure = round(measure, 3)),
  measure_unit_label  TEXT,
  rate_milli_paise    INTEGER NOT NULL CHECK(typeof(rate_milli_paise) = 'integer' AND rate_milli_paise >= 0),
  rate_basis          TEXT    NOT NULL CHECK(rate_basis IN ('per_piece','per_basis')),
  rate_source         TEXT    NOT NULL CHECK(rate_source IN ('variation','axis','group','counter_edit','formula','custom')),
  gross_paise         INTEGER NOT NULL CHECK(gross_paise >= 0),
  line_discount_paise INTEGER NOT NULL DEFAULT 0 CHECK(line_discount_paise >= 0),
  bill_discount_paise INTEGER NOT NULL DEFAULT 0 CHECK(bill_discount_paise >= 0),
  tax_paise           INTEGER NOT NULL DEFAULT 0 CHECK(tax_paise >= 0),
  net_paise           INTEGER NOT NULL CHECK(net_paise >= 0),
  cost_known          INTEGER NOT NULL DEFAULT 0 CHECK(cost_known IN (0,1)),
  cost_rate_milli     INTEGER CHECK(cost_rate_milli IS NULL OR (typeof(cost_rate_milli) = 'integer' AND cost_rate_milli >= 0)),
  cost_basis          TEXT    CHECK(cost_basis IN ('per_piece','per_basis')),
  cost_total_paise    INTEGER CHECK(cost_total_paise >= 0),
  shade_note          TEXT,
  line_order          INTEGER NOT NULL DEFAULT 0,
  created_at          INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER) * 1000),
  created_by          INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  CHECK((cost_known = 0 AND cost_rate_milli IS NULL AND cost_basis IS NULL AND cost_total_paise IS NULL)
    OR (cost_known = 1 AND cost_rate_milli IS NOT NULL AND cost_basis IS NOT NULL AND cost_total_paise IS NOT NULL))
);

-- serves: "lines for this sale"
CREATE INDEX idx_sale_items_sale_id ON sale_items(sale_id);

-- serves: "sale history for this item"
CREATE INDEX idx_sale_items_item_id ON sale_items(item_id);

-- serves: "history sub-section of FormulaDetailsPage" (ADR-016)
CREATE INDEX idx_sale_items_formula_id ON sale_items(formula_id);

CREATE TRIGGER sales_final_bi
BEFORE INSERT ON sales
WHEN NEW.status = 'final'
BEGIN
  SELECT RAISE(ABORT, 'write sale snapshots before finalizing');
END;

CREATE TRIGGER sales_finalize_bu
BEFORE UPDATE OF status ON sales
WHEN NEW.status = 'final' AND OLD.status <> 'final'
BEGIN
  SELECT RAISE(ABORT, 'final sale totals must match the line snapshots')
   WHERE NEW.id <> OLD.id OR NOT (
     SELECT count(*) > 0
       AND sum(max(0, gross_paise - line_discount_paise)) = NEW.subtotal
       AND sum(bill_discount_paise) = NEW.bill_discount
       AND sum(net_paise) = NEW.total
       AND count(CASE WHEN bill_discount_paise > max(0, gross_paise - line_discount_paise)
         OR net_paise <> max(0, gross_paise - line_discount_paise) - bill_discount_paise + tax_paise
         THEN 1 END) = 0
     FROM sale_items WHERE sale_id = OLD.id
   );
END;

-- Tender and refund payments remain separate from the committed sale totals.
CREATE TRIGGER sales_final_bu
BEFORE UPDATE ON sales
WHEN OLD.status = 'final' AND (
  NEW.status <> OLD.status OR NEW.id <> OLD.id OR NEW.no <> OLD.no
  OR NEW.customer_id IS NOT OLD.customer_id OR NEW.date <> OLD.date
  OR NEW.subtotal <> OLD.subtotal OR NEW.bill_discount <> OLD.bill_discount OR NEW.total <> OLD.total
  OR NEW.user_id <> OLD.user_id OR NEW.created_at <> OLD.created_at OR NEW.created_by IS NOT OLD.created_by
  OR NEW.converted_from_id IS NOT OLD.converted_from_id
)
BEGIN
  SELECT RAISE(ABORT, 'finished sale header is immutable');
END;

CREATE TRIGGER sales_final_bd
BEFORE DELETE ON sales
WHEN OLD.status = 'final'
BEGIN
  SELECT RAISE(ABORT, 'finished sale header is immutable');
END;

CREATE TRIGGER sale_items_final_bi
BEFORE INSERT ON sale_items
WHEN (SELECT status FROM sales WHERE id = NEW.sale_id) = 'final'
BEGIN
  SELECT RAISE(ABORT, 'finished sale lines are immutable');
END;

CREATE TRIGGER sale_items_final_bu
BEFORE UPDATE ON sale_items
WHEN EXISTS (SELECT 1 FROM sales WHERE id IN (OLD.sale_id, NEW.sale_id) AND status = 'final')
BEGIN
  SELECT RAISE(ABORT, 'finished sale lines are immutable');
END;

CREATE TRIGGER sale_items_final_bd
BEFORE DELETE ON sale_items
WHEN (SELECT status FROM sales WHERE id = OLD.sale_id) = 'final'
BEGIN
  SELECT RAISE(ABORT, 'finished sale lines are immutable');
END;

CREATE TABLE sale_price_edits (
  id                 INTEGER PRIMARY KEY AUTOINCREMENT,
  sale_id            INTEGER NOT NULL REFERENCES sales(id) ON DELETE RESTRICT,
  sale_item_id       INTEGER NOT NULL REFERENCES sale_items(id) ON DELETE RESTRICT,
  item_id            INTEGER REFERENCES items(id) ON DELETE RESTRICT,
  piece_qty          REAL    NOT NULL CHECK(piece_qty > 0),
  basis_qty          REAL    NOT NULL CHECK(basis_qty > 0),
  measure            REAL    CHECK(measure > 0 AND measure = round(measure, 3)),
  measure_unit_label TEXT,
  before_rate_milli  INTEGER CHECK(before_rate_milli IS NULL OR (typeof(before_rate_milli) = 'integer' AND before_rate_milli >= 0)),
  before_rate_basis  TEXT    CHECK(before_rate_basis IN ('per_piece','per_basis')),
  after_rate_milli   INTEGER NOT NULL CHECK(typeof(after_rate_milli) = 'integer' AND after_rate_milli >= 0),
  after_rate_basis   TEXT    NOT NULL CHECK(after_rate_basis IN ('per_piece','per_basis')),
  before_total_paise INTEGER CHECK(before_total_paise >= 0),
  after_total_paise  INTEGER NOT NULL CHECK(after_total_paise >= 0),
  reference_sale_item_id INTEGER REFERENCES sale_items(id) ON DELETE RESTRICT,
  edited_by          INTEGER NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  edited_at          INTEGER NOT NULL,
  -- Missing catalogue prices have no before rate or amount, not a zero rate.
  CHECK((before_rate_milli IS NULL AND before_rate_basis IS NULL AND before_total_paise IS NULL)
    OR (before_rate_milli IS NOT NULL AND before_rate_basis IS NOT NULL AND before_total_paise IS NOT NULL))
);

CREATE INDEX idx_sale_price_edits_sale ON sale_price_edits(sale_id);
CREATE INDEX idx_sale_price_edits_by ON sale_price_edits(edited_by, edited_at DESC);

CREATE TRIGGER sale_price_edits_bi
BEFORE INSERT ON sale_price_edits
WHEN NOT EXISTS (
  SELECT 1 FROM sale_items
   WHERE id = NEW.sale_item_id AND sale_id = NEW.sale_id AND item_id IS NEW.item_id
)
BEGIN
  SELECT RAISE(ABORT, 'price edit must match its sale line');
END;

CREATE TRIGGER sale_price_edits_bu
BEFORE UPDATE ON sale_price_edits
BEGIN
  SELECT RAISE(ABORT, 'sale_price_edits is append-only');
END;

CREATE TRIGGER sale_price_edits_bd
BEFORE DELETE ON sale_price_edits
BEGIN
  SELECT RAISE(ABORT, 'sale_price_edits is append-only');
END;

CREATE TRIGGER sale_items_audited_identity_bu
BEFORE UPDATE OF id, sale_id, item_id ON sale_items
WHEN (NEW.id <> OLD.id OR NEW.sale_id <> OLD.sale_id OR NEW.item_id IS NOT OLD.item_id)
  AND EXISTS (SELECT 1 FROM sale_price_edits WHERE sale_id = OLD.sale_id AND sale_item_id = OLD.id)
BEGIN
  SELECT RAISE(ABORT, 'cannot change the identity of an audited sale line');
END;

-- G3. Sale payments — source of truth for payment splits
CREATE TABLE sale_payments (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  sale_id      INTEGER NOT NULL REFERENCES sales(id) ON DELETE NO ACTION,
  mode         TEXT    NOT NULL,
  amount_paise INTEGER NOT NULL CHECK(amount_paise > 0),
  reference    TEXT,
  created_at   INTEGER NOT NULL,
  created_by   INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- serves: "payments for this sale"
CREATE INDEX idx_sale_payments_sale_id ON sale_payments(sale_id);

-- serves: "all UPI sales today"
CREATE INDEX idx_sale_payments_mode_created ON sale_payments(mode, created_at DESC);

-- G4. Customer payments (khata settlements)
CREATE TABLE customer_payments (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  customer_id  INTEGER NOT NULL REFERENCES customers(id) ON DELETE NO ACTION,
  sale_id      INTEGER REFERENCES sales(id) ON DELETE NO ACTION,
  mode         TEXT    NOT NULL,
  amount_paise INTEGER NOT NULL CHECK(amount_paise > 0),
  reference    TEXT,
  note         TEXT,
  created_at   INTEGER NOT NULL,
  created_by   INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- serves: "customer ledger"
CREATE INDEX idx_customer_payments_customer_created ON customer_payments(customer_id, created_at DESC);

-- serves: "settlements for this sale"
CREATE INDEX idx_customer_payments_sale_id ON customer_payments(sale_id) WHERE sale_id IS NOT NULL;

-- =====================================================================
-- SECTION H — Returns
-- =====================================================================

-- H1. Sale return documents
CREATE TABLE sale_returns (
  id                INTEGER PRIMARY KEY AUTOINCREMENT,
  sale_id           INTEGER NOT NULL REFERENCES sales(id) ON DELETE NO ACTION,
  refund_total_paise INTEGER NOT NULL DEFAULT 0 CHECK(refund_total_paise >= 0),
  reason            TEXT,
  no                TEXT,                          -- M007: human-readable return number
  date              TEXT,                          -- M17: user-provided logical date (YYYY-MM-DD)
  created_at        INTEGER NOT NULL,
  created_by        INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- serves: "returns for this sale"
CREATE INDEX idx_sale_returns_sale_id ON sale_returns(sale_id);

-- serves: "returns report by date"
CREATE INDEX idx_sale_returns_created ON sale_returns(created_at DESC);

-- H2. Sale return lines
CREATE TABLE sale_return_lines (
  id                  INTEGER PRIMARY KEY AUTOINCREMENT,
  sale_return_id      INTEGER NOT NULL REFERENCES sale_returns(id) ON DELETE RESTRICT,
  sale_item_id        INTEGER NOT NULL REFERENCES sale_items(id) ON DELETE RESTRICT,
  entered_qty         REAL    NOT NULL CHECK(entered_qty > 0),
  entered_unit_id     INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  entered_unit_code   TEXT    NOT NULL,
  entered_unit_label  TEXT    NOT NULL,
  basis_unit_id       INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  basis_unit_code     TEXT    NOT NULL,
  basis_unit_label    TEXT    NOT NULL,
  basis_qty           REAL    NOT NULL CHECK(basis_qty > 0),
  piece_qty           REAL    NOT NULL CHECK(piece_qty > 0),
  measure             REAL    CHECK(measure > 0 AND measure = round(measure, 3)),
  measure_unit_label  TEXT,
  rate_milli_paise    INTEGER NOT NULL CHECK(typeof(rate_milli_paise) = 'integer' AND rate_milli_paise >= 0),
  rate_basis          TEXT    NOT NULL CHECK(rate_basis IN ('per_piece','per_basis')),
  rate_source         TEXT    NOT NULL CHECK(rate_source IN ('variation','axis','group','counter_edit','formula','custom')),
  gross_paise         INTEGER NOT NULL CHECK(gross_paise >= 0),
  line_discount_paise INTEGER NOT NULL DEFAULT 0 CHECK(line_discount_paise >= 0),
  bill_discount_paise INTEGER NOT NULL DEFAULT 0 CHECK(bill_discount_paise >= 0),
  tax_paise           INTEGER NOT NULL DEFAULT 0 CHECK(tax_paise >= 0),
  net_paise           INTEGER NOT NULL CHECK(net_paise >= 0),
  refund_total_paise  INTEGER NOT NULL CHECK(refund_total_paise >= 0 AND refund_total_paise <= net_paise),
  shade_note          TEXT,
  created_at          INTEGER NOT NULL,
  created_by          INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

CREATE INDEX idx_sale_return_lines_sale_item_id ON sale_return_lines(sale_item_id);

CREATE TRIGGER sale_return_lines_refund_cap_bi
BEFORE INSERT ON sale_return_lines
BEGIN
  SELECT RAISE(ABORT, 'refund must reference a line of the original sale')
   WHERE NOT EXISTS (
     SELECT 1 FROM sale_items i JOIN sale_returns r ON r.sale_id = i.sale_id
       JOIN sales s ON s.id = i.sale_id
      WHERE i.id = NEW.sale_item_id AND r.id = NEW.sale_return_id AND s.status = 'final'
   );
  SELECT RAISE(ABORT, 'refund exceeds original sale line net')
   WHERE NEW.refund_total_paise > (SELECT net_paise FROM sale_items WHERE id = NEW.sale_item_id)
     - COALESCE((SELECT sum(refund_total_paise) FROM sale_return_lines
          WHERE sale_item_id = NEW.sale_item_id), 0);
END;

CREATE TRIGGER sale_return_lines_bu
BEFORE UPDATE ON sale_return_lines
BEGIN
  SELECT RAISE(ABORT, 'return lines are immutable');
END;

CREATE TRIGGER sale_return_lines_bd
BEFORE DELETE ON sale_return_lines
BEGIN
  SELECT RAISE(ABORT, 'return lines are immutable');
END;

-- serves: "lines for this return"
CREATE INDEX idx_sale_return_lines_return_id ON sale_return_lines(sale_return_id);

-- H3. Sale return payments (M005)
CREATE TABLE sale_return_payments (
  id                INTEGER PRIMARY KEY AUTOINCREMENT,
  sale_return_id    INTEGER NOT NULL REFERENCES sale_returns(id) ON DELETE NO ACTION,
  mode              TEXT    NOT NULL,
  amount_paise      INTEGER NOT NULL CHECK(amount_paise > 0),
  reference         TEXT,
  created_at        INTEGER NOT NULL,
  created_by        INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- serves: "payments for this return"
CREATE INDEX idx_sale_return_payments_return_id ON sale_return_payments(sale_return_id);

-- serves: "all UPI refunds today"
CREATE INDEX idx_sale_return_payments_mode_created ON sale_return_payments(mode, created_at DESC);

-- =====================================================================
-- SECTION I — Day close
-- =====================================================================

-- I1. Per-location end-of-day settlement.
--
-- Mode is determined at runtime by active cashier count. Single cashier →
-- shop-level close per (day, location_id) with user_id NULL. Multiple
-- cashiers → per-cashier close per (day, location_id, user_id). Both modes
-- coexist via partial unique indexes below.
--
-- `user_id` is nullable: NULL marks a shop-level close, a real user_id marks
-- a per-cashier close. The legacy table-level UNIQUE(day, location_id) is
-- intentionally absent so the two modes can coexist.
CREATE TABLE day_close (
  id                  INTEGER PRIMARY KEY AUTOINCREMENT,
  day                 TEXT    NOT NULL,           -- 'YYYY-MM-DD' (calendar day, NOT epoch)
  location_id         INTEGER NOT NULL REFERENCES locations(id) ON DELETE NO ACTION,
  user_id             INTEGER REFERENCES users(id) ON DELETE NO ACTION,  -- NULL = shop-level close
  opening_cash_paise  INTEGER NOT NULL DEFAULT 0 CHECK(opening_cash_paise >= 0),
  -- No CHECK on the two computed nets: a day whose cash refunds exceed its
  -- cash sales closes with a negative net (B6), and the closing formula
  -- (opening + net + in - out) can go negative with it. Sign enforcement
  -- lives in the app layer per the design axioms above.
  cash_sales_paise    INTEGER NOT NULL DEFAULT 0,
  card_sales_paise    INTEGER NOT NULL DEFAULT 0 CHECK(card_sales_paise >= 0),
  upi_sales_paise     INTEGER NOT NULL DEFAULT 0 CHECK(upi_sales_paise >= 0),
  expenses_paise      INTEGER NOT NULL DEFAULT 0 CHECK(expenses_paise >= 0),
  closing_cash_paise  INTEGER NOT NULL DEFAULT 0,
  actual_cash_paise   INTEGER,                    -- counted; NULL until counted
  variance_paise      INTEGER,                    -- actual_cash - closing_cash; can be negative
  note                TEXT,
  created_at          INTEGER NOT NULL,
  updated_at          INTEGER NOT NULL,
  created_by          INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by          INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  cash_in_paise       INTEGER NOT NULL DEFAULT 0,
  cash_out_paise      INTEGER NOT NULL DEFAULT 0,
  -- Owner re-open supersedes a close instead of deleting it:
  -- the counted cash and the variance that justified the re-open survive.
  -- A stamped row is invisible to every "is this day closed?" query and to
  -- the partial unique indexes below, so the day can be closed again.
  reopened_at         INTEGER,
  reopened_by         INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- serves: "show day-close history for this location"
CREATE INDEX idx_day_close_location_day ON day_close(location_id, day DESC);

-- serves: "show day-close history for this user"
CREATE INDEX idx_day_close_user_id ON day_close(user_id);

-- audit-3 A2: partial unique indexes replace the legacy table-level
-- UNIQUE(day, location_id). They let shop-level (user_id IS NULL) and
-- per-cashier (user_id IS NOT NULL) close rows coexist on the same
-- (day, location_id) without conflict.
-- `reopened_at IS NULL` keeps a superseded row out of the uniqueness scope so
-- a re-close can coexist with the record of the close it replaced.
CREATE UNIQUE INDEX day_close_shop_uniq ON day_close(day, location_id) WHERE user_id IS NULL AND reopened_at IS NULL;
CREATE UNIQUE INDEX day_close_user_uniq ON day_close(day, location_id, user_id) WHERE user_id IS NOT NULL AND reopened_at IS NULL;

-- =====================================================================
-- SECTION J — Daily counters (M005)
-- =====================================================================

-- J1. Invoice / quotation / return numbering
CREATE TABLE daily_counters (
  prefix       TEXT    NOT NULL,
  date         TEXT    NOT NULL,                  -- 'YYYY-MM-DD'
  last_serial  INTEGER NOT NULL DEFAULT 0 CHECK(last_serial >= 0),
  PRIMARY KEY (prefix, date)
);

-- =====================================================================
-- SECTION K — Alerts
-- =====================================================================

-- K1. Alerts
CREATE TABLE alerts (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  kind         TEXT    NOT NULL,
  severity     TEXT    NOT NULL CHECK(severity IN ('info','warning','error')),
  title        TEXT    NOT NULL,
  message      TEXT,
  entity_kind  TEXT,                              -- 'item' | 'sale' | 'purchase' | ...
  entity_id    TEXT,                              -- polymorphic (sku_code, sale_number, ...)
  resolved_at  INTEGER,                           -- NULL = open
  resolved_by  INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  is_active    INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at   INTEGER NOT NULL,
  created_by   INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

-- serves: "active alerts, newest first"
CREATE INDEX idx_alerts_is_active_created ON alerts(is_active, created_at DESC) WHERE is_active = 1;

-- serves: "alerts about this thing"
CREATE INDEX idx_alerts_kind_entity ON alerts(kind, entity_kind, entity_id) WHERE entity_kind IS NOT NULL;

-- serves: retention GC — "drop alerts resolved more than N days ago"
CREATE INDEX idx_alerts_resolved ON alerts(resolved_at) WHERE resolved_at IS NOT NULL;

-- K2. Alert visibility per role
-- CASCADE, not NO ACTION: alerts are the one table the retention GC really
-- deletes from (commands/alerts.rs::cleanup_resolved_alerts), and a surviving
-- satellite row would abort that DELETE and roll back the whole refresh.
CREATE TABLE alert_roles (
  alert_id INTEGER NOT NULL REFERENCES alerts(id) ON DELETE CASCADE,
  role     TEXT    NOT NULL CHECK(role IN ('owner','cashier','stocker')),
  PRIMARY KEY (alert_id, role)
);

-- serves: "what alerts should this cashier see?"
CREATE INDEX idx_alert_roles_role ON alert_roles(role);

-- K3. Per-user read receipts
CREATE TABLE alert_reads (
  alert_id INTEGER NOT NULL REFERENCES alerts(id) ON DELETE CASCADE,
  user_id  INTEGER NOT NULL REFERENCES users(id) ON DELETE NO ACTION,
  read_at  INTEGER NOT NULL,
  PRIMARY KEY (alert_id, user_id)
);

-- serves: "which alerts has this user read?"
CREATE INDEX idx_alert_reads_user ON alert_reads(user_id);

-- =====================================================================
-- SECTION L — Printers (M008)
-- =====================================================================

CREATE TABLE printers (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL UNIQUE,
  use_case TEXT NOT NULL CHECK(use_case IN ('receipt','label')),
  connection_type TEXT NOT NULL CHECK(connection_type IN ('usb','bluetooth','network','serial','system')),
  address TEXT NOT NULL DEFAULT '',
  driver_name TEXT,
  port_name TEXT,
  is_default INTEGER NOT NULL DEFAULT 0 CHECK(is_default IN (0,1)),
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE printer_mappings (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  printer_id INTEGER NOT NULL UNIQUE REFERENCES printers(id) ON DELETE CASCADE,
  label_width_mm INTEGER,
  label_height_mm INTEGER,
  paper_size TEXT CHECK(paper_size IN ('thermal-58mm','thermal-80mm','A4','A5') OR paper_size IS NULL),
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  CHECK (
    (label_width_mm IS NOT NULL AND label_height_mm IS NOT NULL AND paper_size IS NULL) OR
    (paper_size IS NOT NULL AND label_width_mm IS NULL AND label_height_mm IS NULL) OR
    (label_width_mm IS NULL AND label_height_mm IS NULL AND paper_size IS NULL)
  )
);

CREATE UNIQUE INDEX idx_printers_default_per_usecase
  ON printers(use_case) WHERE is_default = 1;

-- Label print audit log
CREATE TABLE label_print_log (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  item_id    INTEGER NOT NULL REFERENCES items(id) ON DELETE NO ACTION,
  barcode    TEXT    NOT NULL,
  qty        INTEGER NOT NULL CHECK(qty > 0),
  format     TEXT    NOT NULL,
  line1      TEXT,
  line2      TEXT,
  user_id    INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  created_at INTEGER NOT NULL,
  tspl_config   TEXT,
  printer       TEXT,
  label_size    TEXT,
  labels_per_row INTEGER
);
CREATE INDEX idx_label_print_log_item_created ON label_print_log(item_id, created_at DESC);
CREATE INDEX idx_label_print_log_created     ON label_print_log(created_at DESC);

-- =====================================================================
-- SEED DATA — reference lookups only
-- =====================================================================
-- User data (Owner, settings singleton, locations Shop/Godown) is seeded
-- by the Rust first_launch_setup wizard, NOT here. This section only
-- inserts lookup values that the wizard and every command assume exist.

-- Stock movement kinds
INSERT INTO stock_movement_kinds (code, label, sign, is_inbound) VALUES
  ('purchase',     'Purchase (vendor inward)',     1, 1),
  ('sale',         'Sale (POS outward)',          -1, 0),
  ('return',       'Customer return',              1, 1),
  ('adjustment',   'Manual adjustment',            0, 0),
  ('damage',       'Damage / write-off',          -1, 0),
  ('recount',      'Recount correction',           0, 0);

-- Base units precede converted units so their references can be verified.
INSERT INTO units (code, label, dimension_class, base_code, factor_to_base, quantity_precision,
                   is_preset, created_at, updated_at) VALUES
  ('pc',   'Piece',       'count',  'pc',    1, 0, 1, 0, 0),
  ('m',    'Metre',       'length', 'm',     1, 3, 1, 0, 0),
  ('sqft', 'Square foot', 'area',   'sqft',  1, 3, 1, 0, 0),
  ('L',    'Litre',       'volume', 'L',     1, 3, 1, 0, 0),
  ('kg',   'Kilogram',    'mass',   'kg',    1, 3, 1, 0, 0);

INSERT INTO units (code, label, dimension_class, base_code, factor_to_base, quantity_precision,
                   is_preset, created_at, updated_at) VALUES
  ('mm',   'Millimetre',        'length', 'm',     0.001, 3, 1, 0, 0),
  ('cm',   'Centimetre',        'length', 'm',     0.01, 3, 1, 0, 0),
  ('in',   'Inch',              'length', 'm',     0.0254, 3, 1, 0, 0),
  ('ft',   'Foot',              'length', 'm',     0.3048, 3, 1, 0, 0),
  ('sqin', 'Square inch',       'area',   'sqft',  1.0/144.0, 3, 1, 0, 0),
  ('sqcm', 'Square centimetre', 'area',   'sqft',  0.00107639104, 3, 1, 0, 0),
  ('sqm',  'Square metre',      'area',   'sqft',  10.7639104, 3, 1, 0, 0),
  ('ml',   'Millilitre',        'volume', 'L',     0.001, 3, 1, 0, 0),
  ('g',    'Gram',              'mass',   'kg',    0.001, 3, 1, 0, 0);

INSERT INTO units (code, label, dimension_class, is_sellable, is_purchase_packaging,
                   is_preset, created_at, updated_at) VALUES
  ('carton', 'Carton', 'count', 0, 1, 1, 0, 0),
  ('roll',   'Roll',   'count', 0, 1, 1, 0, 0),
  ('sack',   'Sack',   'count', 0, 1, 1, 0, 0),
  ('piece',  'Piece',  'count', 0, 1, 1, 0, 0),
  ('box',    'Box',    'count', 0, 1, 1, 0, 0),
  ('bundle', 'Bundle', 'count', 0, 1, 1, 0, 0);

WITH sizes (len, width, pos) AS (VALUES (8,4,1), (8,3,2), (6,4,3), (7,4,4), (6,3,5))
INSERT INTO unit_presets (kind, code, label, dim_length, dim_width, dim_unit_id, sort_order, created_at, updated_at)
SELECT 'sheet_size', len || 'x' || width || '-ft', len || 'x' || width || ' ft',
       len, width, units.id, pos, 0, 0 FROM sizes JOIN units ON units.code = 'ft';

WITH thicknesses (size) AS (VALUES (4), (6), (9), (12), (15), (18), (19))
INSERT INTO unit_presets (kind, code, label, dim_unit_id, value, sort_order, created_at, updated_at)
SELECT 'thickness', size || '-mm', size || ' mm', units.id, size, size, 0, 0
  FROM thicknesses JOIN units ON units.code = 'mm';

WITH packs (size, unit_code, pos) AS (VALUES (200,'ml',1), (500,'ml',2), (1,'L',3),
                                           (4,'L',4), (10,'L',5), (20,'L',6))
INSERT INTO unit_presets (kind, code, label, dim_unit_id, value, sort_order, created_at, updated_at)
SELECT 'paint_pack', size || '-' || unit_code, size || ' ' || unit_code, units.id, size, pos, 0, 0
  FROM packs JOIN units ON units.code = unit_code;

INSERT INTO unit_presets (kind, code, label, dim_unit_id, sort_order, created_at, updated_at)
SELECT 'carton', code, label, id, id, 0, 0 FROM units WHERE is_purchase_packaging = 1;

WITH templates (code, name, stock, basis, placement) AS
  (VALUES ('paint','Paint','pc','per_unit','variation'),
          ('plywood','Plywood','sqft','sqft','axis'),
          ('simple','Simple item','pc','per_unit','group'))
INSERT INTO item_group_templates (code, name, stock_unit_id, sell_unit_id, price_basis,
                                 whole_units_only, rate_placement, created_at, updated_at)
SELECT t.code, t.name, stock.id, sell.id, t.basis, t.code <> 'simple', t.placement, 0, 0
  FROM templates t JOIN units stock ON stock.code = t.stock JOIN units sell ON sell.code = 'pc';

WITH axes (template, position, name, preset_kind) AS
  (VALUES ('paint',1,'Shade',NULL), ('paint',2,'Pack','paint_pack'),
          ('plywood',1,'Thickness','thickness'), ('plywood',2,'Size','sheet_size'))
INSERT INTO item_group_template_axes (template_id, position, name, preset_kind)
SELECT t.id, a.position, a.name, a.preset_kind FROM axes a JOIN item_group_templates t ON t.code = a.template;

-- Customer types (4 known; Retailer is the default)
INSERT INTO customer_types (name, created_at, updated_at) VALUES
  ('Retailer',   0, 0),
  ('Dealer',     0, 0),
  ('Painter',    0, 0),
  ('Contractor', 0, 0);

-- Global sequences
INSERT INTO sequences (name, value) VALUES
  ('sku',         1),
  ('sale_number', 1);

-- Brands (13 reputed Indian paint brands)
INSERT OR IGNORE INTO brands (name, prefix, created_at, updated_at) VALUES
  ('Asian Paints',   'AP', 0, 0),
  ('Berger Paints',  'BG', 0, 0),
  ('Kansai Nerolac', 'KN', 0, 0),
  ('Dulux',          'DL', 0, 0),
  ('Shalimar',       'SH', 0, 0),
  ('British Paints', 'BR', 0, 0),
  ('Nippon Paint',   'NP', 0, 0),
  ('Indigo Paints',  'IN', 0, 0),
  ('Birla Opus',     'BO', 0, 0),
  ('Kamdhenu Paints','KA', 0, 0),
  ('Snowcem',        'SC', 0, 0),
  ('Jenson & Nicholson','JN', 0, 0),
  ('Mysore Paints',  'MY', 0, 0);

-- Brand sequences for seeded brands (each starts at seq = 1)
INSERT OR IGNORE INTO brand_sequences (brand_id, prefix, next_seq, padding, updated_at)
  SELECT id, prefix, 1, 4, 0 FROM brands;

-- =====================================================================
-- SECTION M — Drafts (autosave)
-- =====================================================================

CREATE TABLE IF NOT EXISTS drafts (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE NO ACTION,
  -- 'day_close:YYYY-MM-DD': one Close Day draft per day.
  form_type  TEXT    NOT NULL CHECK(form_type IN ('sale','sale-final','sale-fbill','sale-quotation','purchase','return') OR form_type GLOB 'day_close:*'),
  data_json  TEXT    NOT NULL DEFAULT '{}',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  UNIQUE(user_id, form_type)
);

-- serves: "load last draft for this user + form"
CREATE INDEX IF NOT EXISTS idx_drafts_user ON drafts(user_id);

-- Indexes for paginated list filters and sort order.
CREATE INDEX IF NOT EXISTS idx_items_retail_price ON items(retail_price_paise) WHERE is_active = 1;
CREATE INDEX IF NOT EXISTS idx_items_cost_price ON items(cost_paise) WHERE is_active = 1;
CREATE INDEX IF NOT EXISTS idx_items_created_at ON items(created_at DESC) WHERE is_active = 1;
-- Unpartitioned on purpose: the old `WHERE status != 'cancelled'` predicate
-- excluded nothing ('cancelled' is not a legal status) but stopped SQLite from
-- ever using the index, so date-ranged sales queries full-scanned.
CREATE INDEX IF NOT EXISTS idx_sales_date ON sales(date DESC);
CREATE INDEX IF NOT EXISTS idx_sales_total ON sales(total DESC) WHERE status = 'final';
CREATE INDEX IF NOT EXISTS idx_sale_returns_date ON sale_returns(date DESC) WHERE date IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_sale_returns_refund ON sale_returns(refund_total_paise DESC);
CREATE INDEX IF NOT EXISTS idx_purchases_bill_date ON purchases(bill_date DESC) WHERE is_active = 1;
CREATE INDEX IF NOT EXISTS idx_purchases_bill_number ON purchases(bill_number) WHERE is_active = 1 AND bill_number IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_purchases_total ON purchases(total_paise DESC) WHERE is_active = 1;
CREATE INDEX IF NOT EXISTS idx_customers_type ON customers(customer_type_id) WHERE is_active = 1;
CREATE INDEX IF NOT EXISTS idx_customers_flagged ON customers(is_flagged, name COLLATE NOCASE) WHERE is_active = 1;
CREATE INDEX IF NOT EXISTS idx_customers_balance ON customers(opening_balance_paise DESC) WHERE is_active = 1;
CREATE INDEX IF NOT EXISTS idx_customers_created ON customers(created_at DESC) WHERE is_active = 1;
CREATE INDEX IF NOT EXISTS idx_vendors_balance ON vendors(opening_balance_paise DESC) WHERE is_active = 1;
CREATE INDEX IF NOT EXISTS idx_vendors_created ON vendors(created_at DESC) WHERE is_active = 1;
CREATE INDEX IF NOT EXISTS idx_brands_prefix ON brands(prefix) WHERE is_active = 1 AND prefix IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_brands_created ON brands(created_at DESC) WHERE is_active = 1;
CREATE INDEX IF NOT EXISTS idx_formulas_name ON formulas(name COLLATE NOCASE) WHERE is_active = 1;
CREATE INDEX IF NOT EXISTS idx_day_close_day ON day_close(day DESC);
