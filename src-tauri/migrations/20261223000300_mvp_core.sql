-- Core MVP shop records. Additive and compatible with encrypted SQLite.
-- All monetary values are integer DZD minor units (centimes); never REAL.
-- UTC timestamps are stored as ISO-8601 text.

CREATE TABLE IF NOT EXISTS customers (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    customer_number TEXT NOT NULL UNIQUE CHECK (length(customer_number) BETWEEN 1 AND 32),
    full_name TEXT NOT NULL CHECK (length(trim(full_name)) BETWEEN 1 AND 160),
    phone TEXT NOT NULL CHECK (length(trim(phone)) BETWEEN 3 AND 40),
    email TEXT CHECK (email IS NULL OR length(email) <= 254),
    address TEXT CHECK (address IS NULL OR length(address) <= 500),
    notes TEXT CHECK (notes IS NULL OR length(notes) <= 2000),
    is_archived INTEGER NOT NULL DEFAULT 0 CHECK (is_archived IN (0, 1)),
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1)
);

CREATE INDEX IF NOT EXISTS ix_customers_name ON customers(full_name COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS ix_customers_phone ON customers(phone);
CREATE INDEX IF NOT EXISTS ix_customers_active ON customers(is_archived, updated_at_utc);

CREATE TABLE IF NOT EXISTS devices (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    customer_id TEXT NOT NULL REFERENCES customers(id) ON DELETE RESTRICT,
    device_type TEXT NOT NULL CHECK (device_type IN ('phone', 'tablet', 'other')),
    brand TEXT NOT NULL CHECK (length(trim(brand)) BETWEEN 1 AND 80),
    model TEXT NOT NULL CHECK (length(trim(model)) BETWEEN 1 AND 120),
    serial_number TEXT CHECK (serial_number IS NULL OR length(serial_number) <= 120),
    imei TEXT CHECK (imei IS NULL OR length(imei) BETWEEN 14 AND 16),
    color TEXT CHECK (color IS NULL OR length(color) <= 40),
    notes TEXT CHECK (notes IS NULL OR length(notes) <= 2000),
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1)
);

CREATE INDEX IF NOT EXISTS ix_devices_customer ON devices(customer_id, created_at_utc DESC);
CREATE INDEX IF NOT EXISTS ix_devices_imei ON devices(imei) WHERE imei IS NOT NULL;
CREATE INDEX IF NOT EXISTS ix_devices_serial ON devices(serial_number) WHERE serial_number IS NOT NULL;

CREATE TABLE IF NOT EXISTS repair_orders (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    job_number TEXT NOT NULL UNIQUE CHECK (length(job_number) BETWEEN 1 AND 32),
    customer_id TEXT NOT NULL REFERENCES customers(id) ON DELETE RESTRICT,
    device_id TEXT NOT NULL REFERENCES devices(id) ON DELETE RESTRICT,
    problem_description TEXT NOT NULL CHECK (length(trim(problem_description)) BETWEEN 1 AND 4000),
    diagnosis TEXT CHECK (diagnosis IS NULL OR length(diagnosis) <= 4000),
    repair_notes TEXT CHECK (repair_notes IS NULL OR length(repair_notes) <= 4000),
    status TEXT NOT NULL DEFAULT 'received'
        CHECK (status IN ('received', 'diagnosing', 'waiting_approval', 'waiting_parts', 'in_repair', 'ready', 'delivered', 'cancelled')),
    estimated_cost_minor INTEGER CHECK (estimated_cost_minor IS NULL OR estimated_cost_minor >= 0),
    final_cost_minor INTEGER CHECK (final_cost_minor IS NULL OR final_cost_minor >= 0),
    received_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    promised_at_utc TEXT,
    completed_at_utc TEXT,
    delivered_at_utc TEXT,
    created_by_user_id TEXT REFERENCES users(id) ON DELETE RESTRICT,
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1),
    CHECK (delivered_at_utc IS NULL OR status = 'delivered'),
    CHECK (completed_at_utc IS NULL OR status IN ('ready', 'delivered'))
);

CREATE INDEX IF NOT EXISTS ix_repairs_status_received ON repair_orders(status, received_at_utc DESC);
CREATE INDEX IF NOT EXISTS ix_repairs_customer ON repair_orders(customer_id, received_at_utc DESC);
CREATE INDEX IF NOT EXISTS ix_repairs_device ON repair_orders(device_id, received_at_utc DESC);

CREATE TABLE IF NOT EXISTS repair_order_status_history (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    repair_order_id TEXT NOT NULL REFERENCES repair_orders(id) ON DELETE RESTRICT,
    previous_status TEXT CHECK (previous_status IS NULL OR previous_status IN ('received', 'diagnosing', 'waiting_approval', 'waiting_parts', 'in_repair', 'ready', 'delivered', 'cancelled')),
    new_status TEXT NOT NULL CHECK (new_status IN ('received', 'diagnosing', 'waiting_approval', 'waiting_parts', 'in_repair', 'ready', 'delivered', 'cancelled')),
    note TEXT CHECK (note IS NULL OR length(note) <= 1000),
    changed_by_user_id TEXT REFERENCES users(id) ON DELETE RESTRICT,
    changed_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX IF NOT EXISTS ix_repair_history_order ON repair_order_status_history(repair_order_id, changed_at_utc);

CREATE TABLE IF NOT EXISTS inventory_items (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    sku TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(trim(sku)) BETWEEN 1 AND 64),
    barcode TEXT UNIQUE CHECK (barcode IS NULL OR length(barcode) BETWEEN 4 AND 128),
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 160),
    category TEXT NOT NULL CHECK (length(trim(category)) BETWEEN 1 AND 80),
    brand TEXT CHECK (brand IS NULL OR length(brand) <= 80),
    compatible_models TEXT CHECK (compatible_models IS NULL OR length(compatible_models) <= 1000),
    quantity_on_hand INTEGER NOT NULL DEFAULT 0 CHECK (quantity_on_hand >= 0),
    reorder_level INTEGER NOT NULL DEFAULT 0 CHECK (reorder_level >= 0),
    cost_minor INTEGER NOT NULL DEFAULT 0 CHECK (cost_minor >= 0),
    sale_price_minor INTEGER NOT NULL DEFAULT 0 CHECK (sale_price_minor >= 0),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1)
);

CREATE INDEX IF NOT EXISTS ix_inventory_name ON inventory_items(name COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS ix_inventory_category ON inventory_items(category, is_active);
CREATE INDEX IF NOT EXISTS ix_inventory_low_stock ON inventory_items(quantity_on_hand, reorder_level) WHERE is_active = 1;

CREATE TABLE IF NOT EXISTS inventory_movements (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    inventory_item_id TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    quantity_delta INTEGER NOT NULL CHECK (quantity_delta <> 0),
    movement_type TEXT NOT NULL CHECK (movement_type IN ('opening', 'purchase', 'sale', 'repair_use', 'return', 'adjustment')),
    reference_type TEXT CHECK (reference_type IS NULL OR length(reference_type) <= 40),
    reference_id TEXT CHECK (reference_id IS NULL OR length(reference_id) = 36),
    unit_cost_minor INTEGER CHECK (unit_cost_minor IS NULL OR unit_cost_minor >= 0),
    note TEXT CHECK (note IS NULL OR length(note) <= 1000),
    created_by_user_id TEXT REFERENCES users(id) ON DELETE RESTRICT,
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX IF NOT EXISTS ix_inventory_movements_item ON inventory_movements(inventory_item_id, created_at_utc DESC);

CREATE TRIGGER IF NOT EXISTS trg_inventory_movements_no_update
BEFORE UPDATE ON inventory_movements
BEGIN
    SELECT RAISE(ABORT, 'inventory movements are append-only');
END;

CREATE TRIGGER IF NOT EXISTS trg_inventory_movements_no_delete
BEFORE DELETE ON inventory_movements
BEGIN
    SELECT RAISE(ABORT, 'inventory movements are append-only');
END;

UPDATE app_info SET schema_version = 3 WHERE id = 1;

-- A repair order's selected device must belong to the same customer.
CREATE TRIGGER IF NOT EXISTS trg_repair_order_customer_device_match_insert
BEFORE INSERT ON repair_orders
WHEN NOT EXISTS (
    SELECT 1 FROM devices
    WHERE devices.id = NEW.device_id
      AND devices.customer_id = NEW.customer_id
)
BEGIN
    SELECT RAISE(ABORT, 'repair order customer must own the selected device');
END;

CREATE TRIGGER IF NOT EXISTS trg_repair_order_customer_device_match_update
BEFORE UPDATE OF customer_id, device_id ON repair_orders
WHEN NOT EXISTS (
    SELECT 1 FROM devices
    WHERE devices.id = NEW.device_id
      AND devices.customer_id = NEW.customer_id
)
BEGIN
    SELECT RAISE(ABORT, 'repair order customer must own the selected device');
END;

-- The movement ledger is the source of truth for stock quantity.
-- A movement and its quantity projection update are one SQLite statement/transaction.
CREATE TRIGGER IF NOT EXISTS trg_inventory_movement_apply_quantity
AFTER INSERT ON inventory_movements
BEGIN
    UPDATE inventory_items
       SET quantity_on_hand = quantity_on_hand + NEW.quantity_delta,
           updated_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
           version = version + 1
     WHERE id = NEW.inventory_item_id;
END;

-- Preserve device/customer ownership once a repair record references the device.
CREATE TRIGGER IF NOT EXISTS trg_device_prevent_customer_reassignment_with_repairs
BEFORE UPDATE OF customer_id ON devices
WHEN OLD.customer_id <> NEW.customer_id
 AND EXISTS (SELECT 1 FROM repair_orders WHERE device_id = OLD.id)
BEGIN
    SELECT RAISE(ABORT, 'device ownership is fixed after repair history exists');
END;

-- Repair status history is an append-only operational record.
CREATE TRIGGER IF NOT EXISTS trg_repair_status_history_no_update
BEFORE UPDATE ON repair_order_status_history
BEGIN
    SELECT RAISE(ABORT, 'repair status history is append-only');
END;

CREATE TRIGGER IF NOT EXISTS trg_repair_status_history_no_delete
BEFORE DELETE ON repair_order_status_history
BEGIN
    SELECT RAISE(ABORT, 'repair status history is append-only');
END;
