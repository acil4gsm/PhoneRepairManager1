-- Authentication, roles, permissions, sessions, login attempts, and audit events.
-- This migration is additive. It does not inspect, rewrite, or replace the encrypted database key.
-- Timestamps are UTC ISO-8601 text values; application writes must use UTC.
-- SQLx migration version: 20261223000200

CREATE TABLE IF NOT EXISTS users (
    id TEXT PRIMARY KEY NOT NULL
        CHECK (length(id) = 36),
    username TEXT NOT NULL
        CHECK (length(username) BETWEEN 3 AND 64),
    username_normalized TEXT NOT NULL COLLATE BINARY
        CHECK (
            length(username_normalized) BETWEEN 3 AND 64
            AND username_normalized = lower(username_normalized)
            AND username_normalized NOT GLOB '*[^a-z0-9._-]*'
        ),
    display_name TEXT NOT NULL
        CHECK (length(trim(display_name)) BETWEEN 1 AND 120),
    password_hash TEXT NOT NULL
        CHECK (substr(password_hash, 1, 10) = '$argon2id$'),
    is_active INTEGER NOT NULL DEFAULT 1
        CHECK (is_active IN (0, 1)),
    is_super_admin INTEGER NOT NULL DEFAULT 0
        CHECK (is_super_admin IN (0, 1)),
    password_changed_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    last_login_at_utc TEXT,
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    archived_at_utc TEXT,
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1),
    CHECK (archived_at_utc IS NULL OR is_active = 0),
    CHECK (is_super_admin = 0 OR (is_active = 1 AND archived_at_utc IS NULL))
);

CREATE UNIQUE INDEX IF NOT EXISTS ux_users_username_normalized
    ON users(username_normalized);

CREATE INDEX IF NOT EXISTS ix_users_active_display_name
    ON users(is_active, display_name COLLATE NOCASE)
    WHERE archived_at_utc IS NULL;

-- V1.0 has exactly one protected Super Admin identity.
CREATE UNIQUE INDEX IF NOT EXISTS ux_users_single_super_admin
    ON users(is_super_admin)
    WHERE is_super_admin = 1;

CREATE TABLE IF NOT EXISTS roles (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    code TEXT NOT NULL UNIQUE COLLATE BINARY
        CHECK (length(code) BETWEEN 2 AND 64 AND code = lower(code)),
    name_key TEXT NOT NULL CHECK (length(name_key) BETWEEN 1 AND 120),
    description TEXT,
    is_system INTEGER NOT NULL DEFAULT 1 CHECK (is_system IN (0, 1)),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS permissions (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    code TEXT NOT NULL UNIQUE COLLATE BINARY
        CHECK (length(code) BETWEEN 3 AND 100 AND code = lower(code)),
    module TEXT NOT NULL CHECK (length(module) BETWEEN 2 AND 40),
    action TEXT NOT NULL CHECK (length(action) BETWEEN 2 AND 40),
    description_key TEXT NOT NULL CHECK (length(description_key) BETWEEN 1 AND 120),
    is_system INTEGER NOT NULL DEFAULT 1 CHECK (is_system IN (0, 1))
);

CREATE TABLE IF NOT EXISTS user_roles (
    user_id TEXT NOT NULL,
    role_id TEXT NOT NULL,
    granted_by TEXT,
    granted_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (user_id, role_id),
    FOREIGN KEY (user_id) REFERENCES users(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY (role_id) REFERENCES roles(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY (granted_by) REFERENCES users(id) ON UPDATE RESTRICT ON DELETE SET NULL
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS ix_user_roles_role_id ON user_roles(role_id);

CREATE TABLE IF NOT EXISTS role_permissions (
    role_id TEXT NOT NULL,
    permission_id TEXT NOT NULL,
    granted_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (role_id, permission_id),
    FOREIGN KEY (role_id) REFERENCES roles(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY (permission_id) REFERENCES permissions(id) ON UPDATE RESTRICT ON DELETE RESTRICT
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS ix_role_permissions_permission_id
    ON role_permissions(permission_id);

CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    user_id TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE COLLATE BINARY
        CHECK (length(token_hash) = 64 AND token_hash NOT GLOB '*[^0-9a-f]*'),
    client_instance_id TEXT,
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    last_activity_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    expires_at_utc TEXT NOT NULL,
    revoked_at_utc TEXT,
    revocation_reason TEXT,
    FOREIGN KEY (user_id) REFERENCES users(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    CHECK (expires_at_utc > created_at_utc),
    CHECK (
        (revoked_at_utc IS NULL AND revocation_reason IS NULL)
        OR
        (revoked_at_utc IS NOT NULL AND revocation_reason IS NOT NULL)
    )
);

CREATE INDEX IF NOT EXISTS ix_sessions_user_active
    ON sessions(user_id, expires_at_utc)
    WHERE revoked_at_utc IS NULL;

CREATE INDEX IF NOT EXISTS ix_sessions_expiry ON sessions(expires_at_utc);

CREATE TABLE IF NOT EXISTS login_attempts (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    username_normalized TEXT NOT NULL
        CHECK (length(username_normalized) BETWEEN 1 AND 64),
    client_instance_id TEXT,
    occurred_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    succeeded INTEGER NOT NULL CHECK (succeeded IN (0, 1)),
    failure_code TEXT,
    CHECK (
        (succeeded = 1 AND failure_code IS NULL)
        OR
        (succeeded = 0 AND failure_code IS NOT NULL)
    )
);

CREATE INDEX IF NOT EXISTS ix_login_attempts_username_time
    ON login_attempts(username_normalized, occurred_at_utc DESC);

CREATE INDEX IF NOT EXISTS ix_login_attempts_time
    ON login_attempts(occurred_at_utc DESC);

CREATE TABLE IF NOT EXISTS audit_events (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    occurred_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    actor_user_id TEXT,
    client_instance_id TEXT,
    action_code TEXT NOT NULL CHECK (length(action_code) BETWEEN 3 AND 120),
    entity_type TEXT,
    entity_id TEXT,
    result TEXT NOT NULL CHECK (result IN ('success', 'denied', 'failure')),
    reason_code TEXT,
    request_id TEXT,
    correlation_id TEXT,
    details_json TEXT NOT NULL DEFAULT '{}'
        CHECK (json_valid(details_json) AND json_type(details_json) = 'object'),
    FOREIGN KEY (actor_user_id) REFERENCES users(id) ON UPDATE RESTRICT ON DELETE RESTRICT
);

CREATE INDEX IF NOT EXISTS ix_audit_events_time
    ON audit_events(occurred_at_utc DESC);

CREATE INDEX IF NOT EXISTS ix_audit_events_actor_time
    ON audit_events(actor_user_id, occurred_at_utc DESC);

CREATE INDEX IF NOT EXISTS ix_audit_events_entity
    ON audit_events(entity_type, entity_id, occurred_at_utc DESC);

-- Protect the immutable Super Admin invariant at the database boundary as well as in Rust.
CREATE TRIGGER IF NOT EXISTS trg_users_prevent_super_admin_delete
BEFORE DELETE ON users
WHEN OLD.is_super_admin = 1
BEGIN
    SELECT RAISE(ABORT, 'super_admin_cannot_be_deleted');
END;

CREATE TRIGGER IF NOT EXISTS trg_users_prevent_super_admin_demotion
BEFORE UPDATE OF is_super_admin ON users
WHEN OLD.is_super_admin = 1 AND NEW.is_super_admin = 0
BEGIN
    SELECT RAISE(ABORT, 'super_admin_cannot_be_demoted');
END;

CREATE TRIGGER IF NOT EXISTS trg_users_prevent_last_super_admin_deactivation
BEFORE UPDATE OF is_active, archived_at_utc ON users
WHEN OLD.is_super_admin = 1
 AND OLD.is_active = 1
 AND (NEW.is_active = 0 OR NEW.archived_at_utc IS NOT NULL)
 AND (
     SELECT COUNT(*) FROM users
     WHERE is_super_admin = 1
       AND is_active = 1
       AND archived_at_utc IS NULL
       AND id <> OLD.id
 ) = 0
BEGIN
    SELECT RAISE(ABORT, 'last_active_super_admin_required');
END;

-- Audit events are append-only. Corrections are represented by new events.
CREATE TRIGGER IF NOT EXISTS trg_audit_events_prevent_update
BEFORE UPDATE ON audit_events
BEGIN
    SELECT RAISE(ABORT, 'audit_events_are_append_only');
END;

CREATE TRIGGER IF NOT EXISTS trg_audit_events_prevent_delete
BEFORE DELETE ON audit_events
BEGIN
    SELECT RAISE(ABORT, 'audit_events_are_append_only');
END;

-- Stable role IDs are deterministic to keep seeded references reproducible.
INSERT OR IGNORE INTO roles (id, code, name_key, description, is_system) VALUES
('00000000-0000-4000-8000-000000000001', 'administrator', 'roles.administrator', 'Shop administrator', 1),
('00000000-0000-4000-8000-000000000002', 'manager', 'roles.manager', 'Shop operations manager', 1),
('00000000-0000-4000-8000-000000000003', 'technician', 'roles.technician', 'Repair technician', 1),
('00000000-0000-4000-8000-000000000004', 'salesperson', 'roles.salesperson', 'Sales operator', 1),
('00000000-0000-4000-8000-000000000005', 'cashier', 'roles.cashier', 'Cash desk operator', 1),
('00000000-0000-4000-8000-000000000006', 'inventory_clerk', 'roles.inventory_clerk', 'Inventory operator', 1),
('00000000-0000-4000-8000-000000000007', 'viewer', 'roles.viewer', 'Read-only access', 1);

INSERT OR IGNORE INTO permissions (id, code, module, action, description_key) VALUES
('10000000-0000-4000-8000-000000000001', 'users.read', 'users', 'read', 'permissions.users.read'),
('10000000-0000-4000-8000-000000000002', 'users.manage', 'users', 'manage', 'permissions.users.manage'),
('10000000-0000-4000-8000-000000000003', 'roles.manage', 'roles', 'manage', 'permissions.roles.manage'),
('10000000-0000-4000-8000-000000000004', 'customers.read', 'customers', 'read', 'permissions.customers.read'),
('10000000-0000-4000-8000-000000000005', 'customers.write', 'customers', 'write', 'permissions.customers.write'),
('10000000-0000-4000-8000-000000000006', 'devices.read', 'devices', 'read', 'permissions.devices.read'),
('10000000-0000-4000-8000-000000000007', 'devices.write', 'devices', 'write', 'permissions.devices.write'),
('10000000-0000-4000-8000-000000000008', 'repairs.read', 'repairs', 'read', 'permissions.repairs.read'),
('10000000-0000-4000-8000-000000000009', 'repairs.manage', 'repairs', 'manage', 'permissions.repairs.manage'),
('10000000-0000-4000-8000-000000000010', 'inventory.read', 'inventory', 'read', 'permissions.inventory.read'),
('10000000-0000-4000-8000-000000000011', 'inventory.manage', 'inventory', 'manage', 'permissions.inventory.manage'),
('10000000-0000-4000-8000-000000000012', 'purchasing.read', 'purchasing', 'read', 'permissions.purchasing.read'),
('10000000-0000-4000-8000-000000000013', 'purchasing.manage', 'purchasing', 'manage', 'permissions.purchasing.manage'),
('10000000-0000-4000-8000-000000000014', 'sales.read', 'sales', 'read', 'permissions.sales.read'),
('10000000-0000-4000-8000-000000000015', 'sales.create', 'sales', 'create', 'permissions.sales.create'),
('10000000-0000-4000-8000-000000000016', 'sales.return', 'sales', 'return', 'permissions.sales.return'),
('10000000-0000-4000-8000-000000000017', 'payments.read', 'payments', 'read', 'permissions.payments.read'),
('10000000-0000-4000-8000-000000000018', 'payments.manage', 'payments', 'manage', 'permissions.payments.manage'),
('10000000-0000-4000-8000-000000000019', 'cash.manage', 'cash', 'manage', 'permissions.cash.manage'),
('10000000-0000-4000-8000-000000000020', 'documents.issue', 'documents', 'issue', 'permissions.documents.issue'),
('10000000-0000-4000-8000-000000000021', 'reports.read', 'reports', 'read', 'permissions.reports.read'),
('10000000-0000-4000-8000-000000000022', 'audit.read', 'audit', 'read', 'permissions.audit.read'),
('10000000-0000-4000-8000-000000000023', 'settings.manage', 'settings', 'manage', 'permissions.settings.manage'),
('10000000-0000-4000-8000-000000000024', 'backup.manage', 'backup', 'manage', 'permissions.backup.manage'),
('10000000-0000-4000-8000-000000000025', 'lan.manage', 'lan', 'manage', 'permissions.lan.manage');

-- Administrator receives all ordinary permissions; Super Admin is a protected user flag
-- and is not represented as an assignable role.
INSERT OR IGNORE INTO role_permissions (role_id, permission_id)
SELECT '00000000-0000-4000-8000-000000000001', id FROM permissions;

-- Manager: operational access without user/role administration, security settings, or LAN pairing.
INSERT OR IGNORE INTO role_permissions (role_id, permission_id)
SELECT '00000000-0000-4000-8000-000000000002', id FROM permissions
WHERE code IN (
    'users.read', 'customers.read', 'customers.write', 'devices.read', 'devices.write',
    'repairs.read', 'repairs.manage', 'inventory.read', 'inventory.manage',
    'purchasing.read', 'purchasing.manage', 'sales.read', 'sales.create', 'sales.return',
    'payments.read', 'payments.manage', 'cash.manage', 'documents.issue',
    'reports.read', 'audit.read', 'backup.manage'
);

-- Technician: repair and customer/device context, without financial administration.
INSERT OR IGNORE INTO role_permissions (role_id, permission_id)
SELECT '00000000-0000-4000-8000-000000000003', id FROM permissions
WHERE code IN ('customers.read', 'devices.read', 'devices.write', 'repairs.read', 'repairs.manage', 'inventory.read');

-- Salesperson: customer/device lookup, sales and document issuance.
INSERT OR IGNORE INTO role_permissions (role_id, permission_id)
SELECT '00000000-0000-4000-8000-000000000004', id FROM permissions
WHERE code IN ('customers.read', 'customers.write', 'devices.read', 'devices.write', 'inventory.read', 'sales.read', 'sales.create', 'documents.issue', 'reports.read');

-- Cashier: sales settlement, payments and cash desk.
INSERT OR IGNORE INTO role_permissions (role_id, permission_id)
SELECT '00000000-0000-4000-8000-000000000005', id FROM permissions
WHERE code IN ('customers.read', 'sales.read', 'sales.create', 'sales.return', 'payments.read', 'payments.manage', 'cash.manage', 'documents.issue', 'reports.read');

-- Inventory clerk: stock and purchasing operations.
INSERT OR IGNORE INTO role_permissions (role_id, permission_id)
SELECT '00000000-0000-4000-8000-000000000006', id FROM permissions
WHERE code IN ('inventory.read', 'inventory.manage', 'purchasing.read', 'purchasing.manage', 'reports.read');

-- Viewer: read-only access to non-sensitive operational information.
INSERT OR IGNORE INTO role_permissions (role_id, permission_id)
SELECT '00000000-0000-4000-8000-000000000007', id FROM permissions
WHERE code IN ('customers.read', 'devices.read', 'repairs.read', 'inventory.read', 'purchasing.read', 'sales.read', 'payments.read', 'reports.read');

UPDATE app_info SET schema_version = 2 WHERE id = 1;

-- Authentication attempts are security evidence and must remain append-only.
CREATE TRIGGER IF NOT EXISTS trg_login_attempts_prevent_update
BEFORE UPDATE ON login_attempts
BEGIN
    SELECT RAISE(ABORT, 'login_attempts_are_append_only');
END;

CREATE TRIGGER IF NOT EXISTS trg_login_attempts_prevent_delete
BEFORE DELETE ON login_attempts
BEGIN
    SELECT RAISE(ABORT, 'login_attempts_are_append_only');
END;

-- A session's owner and token digest are immutable. Revocation is terminal.
CREATE TRIGGER IF NOT EXISTS trg_sessions_prevent_identity_change
BEFORE UPDATE OF id, user_id, token_hash, created_at_utc ON sessions
BEGIN
    SELECT RAISE(ABORT, 'session_identity_is_immutable');
END;

CREATE TRIGGER IF NOT EXISTS trg_sessions_prevent_unrevoke
BEFORE UPDATE OF revoked_at_utc, revocation_reason ON sessions
WHEN OLD.revoked_at_utc IS NOT NULL
 AND (NEW.revoked_at_utc IS NULL OR NEW.revocation_reason IS NULL)
BEGIN
    SELECT RAISE(ABORT, 'session_revocation_is_terminal');
END;
