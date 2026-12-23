-- MVP operational foundation: customers, devices, repair jobs, and basic inventory.
-- All monetary values are integer DZD centimes. No floating-point money is stored.
-- Inventory is tracked through an append-only stock movement ledger.

CREATE TABLE IF NOT EXISTS customers (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    full_name TEXT NOT NULL CHECK (length(trim(full_name)) BETWEEN 1 AND 160),
    phone TEXT CHECK (phone IS NULL OR length(trim(phone)) BETWEEN 3 AND 40),
    email TEXT CHECK (email IS NULL OR length(trim(email)) <= 254),
    address TEXT CHECK (address IS NULL OR length(trim(address)) <= 500),
    notes TEXT CHECK (notes IS NULL OR length(notes) <= 4000),
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    archived_at_utc TEXT,
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1)
);

CREATE INDEX IF NOT EXISTS ix_customers_name
    ON customers(full_name COLLATE NOCASE)
    WHERE archived_at_utc IS NULL;
CREATE INDEX IF NOT EXISTS ix_customers_phone
    ON customers(phone)
    WHERE phone IS NOT NULL AND archived_at_utc IS NULL;

CREATE TABLE IF NOT EXISTS devices (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    customer_id TEXT NOT NULL,
    device_type TEXT NOT NULL CHECK (device_type IN ('phone', 'tablet', 'watch', 'other')),
    brand TEXT NOT NULL CHECK (length(trim(brand)) BETWEEN 1 AND 80),
    model TEXT NOT NULL CHECK (length(trim(model)) BETWEEN 1 AND 120),
    color TEXT CHECK (color IS NULL OR length(color) <= 60),
    serial_number TEXT CHECK (serial_number IS NULL OR length(trim(serial_number)) BETWEEN 1 AND 120),
    imei TEXT CHECK (
        imei IS NULL OR
        (length(imei) = 15 AND imei NOT GLOB '*[^0-9]*')
    ),
    notes TEXT CHECK (notes IS NULL OR length(notes) <= 4000),
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    archived_at_utc TEXT,
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1),
    FOREIGN KEY (customer_id) REFERENCES customers(id) ON UPDATE RESTRICT ON DELETE RESTRICT
);

CREATE INDEX IF NOT EXISTS ix_devices_customer
    ON devices(customer_id, created_at_utc DESC)
    WHERE archived_at_utc IS NULL;
CREATE UNIQUE INDEX IF NOT EXISTS ux_devices_imei
    ON devices(imei)
    WHERE imei IS NOT NULL AND archived_at_utc IS NULL;

CREATE TABLE IF NOT EXISTS repair_job_number_sequence (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    next_value INTEGER NOT NULL CHECK (next_value >= 1)
);
INSERT OR IGNORE INTO repair_job_number_sequence (id, next_value) VALUES (1, 1);

CREATE TABLE IF NOT EXISTS repair_jobs (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    job_number INTEGER NOT NULL UNIQUE CHECK (job_number >= 1),
    customer_id TEXT NOT NULL,
    device_id TEXT NOT NULL,
    title TEXT NOT NULL CHECK (length(trim(title)) BETWEEN 3 AND 160),
    problem_description TEXT NOT NULL CHECK (length(trim(problem_description)) BETWEEN 3 AND 4000),
    diagnosis TEXT CHECK (diagnosis IS NULL OR length(diagnosis) <= 4000),
    status TEXT NOT NULL DEFAULT 'received'
        CHECK (status IN ('received', 'diagnosing', 'waiting_approval', 'waiting_parts',
                          'in_progress', 'ready_for_pickup', 'delivered', 'cancelled')),
    priority TEXT NOT NULL DEFAULT 'normal'
        CHECK (priority IN ('low', 'normal', 'high', 'urgent')),
    received_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    expected_completion_at_utc TEXT,
    completed_at_utc TEXT,
    delivered_at_utc TEXT,
    labor_cost_minor INTEGER NOT NULL DEFAULT 0 CHECK (labor_cost_minor >= 0),
    parts_cost_minor INTEGER NOT NULL DEFAULT 0 CHECK (parts_cost_minor >= 0),
    total_cost_minor INTEGER NOT NULL DEFAULT 0 CHECK (
        total_cost_minor >= 0 AND total_cost_minor = labor_cost_minor + parts_cost_minor
    ),
    warranty_days INTEGER NOT NULL DEFAULT 0 CHECK (warranty_days BETWEEN 0 AND 3650),
    internal_notes TEXT CHECK (internal_notes IS NULL OR length(internal_notes) <= 4000),
    created_by_user_id TEXT,
    assigned_to_user_id TEXT,
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1),
    FOREIGN KEY (customer_id) REFERENCES customers(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY (device_id) REFERENCES devices(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY (created_by_user_id) REFERENCES users(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY (assigned_to_user_id) REFERENCES users(id) ON UPDATE RESTRICT ON DELETE RESTRICT
);

CREATE INDEX IF NOT EXISTS ix_repair_jobs_status_received
    ON repair_jobs(status, received_at_utc DESC);
CREATE INDEX IF NOT EXISTS ix_repair_jobs_customer
    ON repair_jobs(customer_id, received_at_utc DESC);
CREATE INDEX IF NOT EXISTS ix_repair_jobs_device
    ON repair_jobs(device_id, received_at_utc DESC);
CREATE INDEX IF NOT EXISTS ix_repair_jobs_assignee
    ON repair_jobs(assigned_to_user_id, status)
    WHERE assigned_to_user_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS repair_job_events (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    repair_job_id TEXT NOT NULL,
    event_code TEXT NOT NULL CHECK (length(event_code) BETWEEN 3 AND 80),
    from_status TEXT,
    to_status TEXT,
    note TEXT CHECK (note IS NULL OR length(note) <= 2000),
    actor_user_id TEXT,
    occurred_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    FOREIGN KEY (repair_job_id) REFERENCES repair_jobs(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY (actor_user_id) REFERENCES users(id) ON UPDATE RESTRICT ON DELETE RESTRICT
);
CREATE INDEX IF NOT EXISTS ix_repair_job_events_job_time
    ON repair_job_events(repair_job_id, occurred_at_utc DESC);

CREATE TRIGGER IF NOT EXISTS trg_repair_job_events_no_update
BEFORE UPDATE ON repair_job_events
BEGIN
    SELECT RAISE(ABORT, 'repair_job_events_are_append_only');
END;
CREATE TRIGGER IF NOT EXISTS trg_repair_job_events_no_delete
BEFORE DELETE ON repair_job_events
BEGIN
    SELECT RAISE(ABORT, 'repair_job_events_are_append_only');
END;

CREATE TABLE IF NOT EXISTS inventory_categories (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    name TEXT NOT NULL COLLATE NOCASE CHECK (length(trim(name)) BETWEEN 1 AND 100),
    description TEXT CHECK (description IS NULL OR length(description) <= 500),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    UNIQUE (name)
);

CREATE TABLE IF NOT EXISTS inventory_items (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    category_id TEXT,
    sku TEXT NOT NULL COLLATE NOCASE CHECK (length(trim(sku)) BETWEEN 1 AND 80),
    barcode TEXT COLLATE NOCASE CHECK (barcode IS NULL OR length(trim(barcode)) BETWEEN 1 AND 120),
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 180),
    description TEXT CHECK (description IS NULL OR length(description) <= 2000),
    unit TEXT NOT NULL DEFAULT 'piece' CHECK (unit IN ('piece', 'pack', 'meter', 'set', 'other')),
    quantity_on_hand INTEGER NOT NULL DEFAULT 0 CHECK (quantity_on_hand >= 0),
    minimum_quantity INTEGER NOT NULL DEFAULT 0 CHECK (minimum_quantity >= 0),
    cost_price_minor INTEGER NOT NULL DEFAULT 0 CHECK (cost_price_minor >= 0),
    selling_price_minor INTEGER NOT NULL DEFAULT 0 CHECK (selling_price_minor >= 0),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1),
    FOREIGN KEY (category_id) REFERENCES inventory_categories(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    UNIQUE (sku)
);

CREATE UNIQUE INDEX IF NOT EXISTS ux_inventory_items_barcode
    ON inventory_items(barcode)
    WHERE barcode IS NOT NULL;
CREATE INDEX IF NOT EXISTS ix_inventory_items_name
    ON inventory_items(name COLLATE NOCASE)
    WHERE is_active = 1;
CREATE INDEX IF NOT EXISTS ix_inventory_items_low_stock
    ON inventory_items(quantity_on_hand, minimum_quantity)
    WHERE is_active = 1;

CREATE TABLE IF NOT EXISTS stock_movements (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    inventory_item_id TEXT NOT NULL,
    movement_type TEXT NOT NULL
        CHECK (movement_type IN ('opening_balance', 'purchase', 'adjustment_in',
                                 'adjustment_out', 'repair_usage', 'sale', 'customer_return')),
    quantity_delta INTEGER NOT NULL CHECK (quantity_delta <> 0),
    balance_after INTEGER NOT NULL CHECK (balance_after >= 0),
    unit_cost_minor INTEGER NOT NULL DEFAULT 0 CHECK (unit_cost_minor >= 0),
    reference_type TEXT CHECK (reference_type IS NULL OR length(reference_type) <= 40),
    reference_id TEXT CHECK (reference_id IS NULL OR length(reference_id) <= 80),
    note TEXT CHECK (note IS NULL OR length(note) <= 1000),
    actor_user_id TEXT,
    occurred_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    FOREIGN KEY (inventory_item_id) REFERENCES inventory_items(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY (actor_user_id) REFERENCES users(id) ON UPDATE RESTRICT ON DELETE RESTRICT
);

CREATE INDEX IF NOT EXISTS ix_stock_movements_item_time
    ON stock_movements(inventory_item_id, occurred_at_utc DESC);

CREATE TRIGGER IF NOT EXISTS trg_stock_movements_validate_balance
BEFORE INSERT ON stock_movements
BEGIN
    SELECT CASE
        WHEN NOT EXISTS (
            SELECT 1 FROM inventory_items
            WHERE id = NEW.inventory_item_id
              AND quantity_on_hand + NEW.quantity_delta = NEW.balance_after
              AND quantity_on_hand + NEW.quantity_delta >= 0
        )
        THEN RAISE(ABORT, 'invalid_stock_movement_balance')
    END;
END;

CREATE TRIGGER IF NOT EXISTS trg_stock_movements_apply_balance
AFTER INSERT ON stock_movements
BEGIN
    UPDATE inventory_items
       SET quantity_on_hand = NEW.balance_after,
           updated_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
           version = version + 1
     WHERE id = NEW.inventory_item_id;
END;

CREATE TRIGGER IF NOT EXISTS trg_stock_movements_no_update
BEFORE UPDATE ON stock_movements
BEGIN
    SELECT RAISE(ABORT, 'stock_movements_are_append_only');
END;
CREATE TRIGGER IF NOT EXISTS trg_stock_movements_no_delete
BEFORE DELETE ON stock_movements
BEGIN
    SELECT RAISE(ABORT, 'stock_movements_are_append_only');
END;

CREATE TRIGGER IF NOT EXISTS trg_repair_job_device_customer_match_insert
BEFORE INSERT ON repair_jobs
WHEN NOT EXISTS (
    SELECT 1 FROM devices
     WHERE id = NEW.device_id AND customer_id = NEW.customer_id
)
BEGIN
    SELECT RAISE(ABORT, 'repair_job_device_customer_mismatch');
END;

CREATE TRIGGER IF NOT EXISTS trg_repair_job_device_customer_match_update
BEFORE UPDATE OF customer_id, device_id ON repair_jobs
WHEN NOT EXISTS (
    SELECT 1 FROM devices
     WHERE id = NEW.device_id AND customer_id = NEW.customer_id
)
BEGIN
    SELECT RAISE(ABORT, 'repair_job_device_customer_mismatch');
END;

UPDATE app_info SET schema_version = 3 WHERE id = 1;
