# V1.0 Column-Level Data Dictionary — Draft for Review

**Status:** Proposed logical data dictionary only. No SQL, migration, database edit or runtime implementation is included.
**Baseline:** bootstrap schema version 1 currently contains only `app_info`.
**Companion documents:** `v1-data-and-service-boundaries.md`, `ux-localization-and-logical-schema-review.md`, and `logical-entity-relationships-and-constraints.md`.

## 1. Type and naming conventions

This dictionary uses portable logical types, not final SQLite declarations:
- `ID`: opaque stable identifier (UUID/ULID format to be selected; stored consistently as text or binary).
- `TEXT(n)`: bounded text with application validation; SQLite does not enforce declared VARCHAR length by itself.
- `INTEGER`: signed 64-bit integer.
- `BOOL`: logical boolean stored as constrained integer 0/1.
- `UTC_TS`: canonical UTC timestamp string or integer epoch; choose one representation consistently before DDL.
- `MONEY_MINOR`: signed integer in DZD minor units, always accompanied by currency code.
- `QTY_SCALED`: signed integer quantity at a product-defined fixed scale; the scale and base unit must be explicit and immutable for posted history.
- `HASH`: fixed-format cryptographic digest.
- `JSON`: validated versioned structured data only where relational columns are not appropriate; never use unvalidated JSON for permissions, money, quantities or critical state.

Column suffix conventions: `_id` references an entity; `_at` is UTC timestamp; `_by_user_id` identifies actor; `_minor` is money; `_qty_scaled` is quantity; `_version` is optimistic concurrency version; `_snapshot` is immutable historical content.

All tables should normally include a primary key, creation timestamp and (for mutable master/operational rows) update timestamp and version. Append-only event/ledger rows should not have mutable update timestamps. The per-table entries below call out exceptions and sensitive fields.

## 2. Platform and configuration

### app_info (existing bootstrap table)
| Field | Logical type | Null | Rule / sensitivity |
|---|---|---:|---|
| id | INTEGER | No | Singleton key, exactly 1. |
| schema_version | INTEGER | No | Existing compatibility marker; decide relationship to SQLx migration history. |
| created_at | UTC_TS/TEXT | No | Existing default currently SQLite CURRENT_TIMESTAMP; normalize policy before relying on it. |

Do not silently repurpose this table as a general settings store.

### shop_settings (proposed)
| Field | Type | Null | Rule |
|---|---|---:|---|
| setting_key | TEXT | No | Unique stable key; allowlist known keys. |
| setting_value | validated typed value | No | Sensitive/security-critical settings require typed representation and validation. |
| value_version | INTEGER | No | Schema version for the value format. |
| updated_at | UTC_TS | No | Audit-worthy setting changes. |
| updated_by_user_id | ID | Yes | Null only during first-run/system bootstrap. |

Business week start defaults to Saturday; Super Admin may change it. Store language preference per user and shop defaults separately. Store timezone explicitly. Never store encryption keys, recovery passwords or session tokens here.

## 3. Identity and access

### users
| Field | Type | Null | Rule / sensitivity |
|---|---|---:|---|
| id | ID | No | Primary key. |
| username_normalized | TEXT | No | Unique after deterministic normalization; login identifier. |
| username_display | TEXT | No | User-facing form; avoid using as uniqueness authority. |
| display_name | TEXT | No | Required bounded display label. |
| password_verifier | TEXT | No | Argon2id encoded verifier only; highly sensitive. |
| is_active | BOOL | No | Disabled users cannot authenticate. |
| is_protected_super_admin | BOOL | No | Exactly one protected identity after bootstrap; invariant, not ordinary editable field. |
| preferred_language | TEXT | Yes | Allowlist en/ar/fr. |
| created_at / updated_at | UTC_TS | No | UTC. |
| version | INTEGER | No | Optimistic concurrency. |

No plaintext password, reversible password encryption, password hint or security-answer field. Do not include password verifier in ordinary exports or audit diffs.

### roles
| Field | Type | Null | Rule |
|---|---|---:|---|
| id | ID | No | Primary key. |
| role_key | TEXT | No | Unique stable machine key. |
| display_name_key | TEXT | No | Localization resource key, not translated text as identity. |
| is_system_role | BOOL | No | System roles cannot be destructively edited. |
| is_active | BOOL | No | Retire rather than delete when referenced. |
| created_at / updated_at | UTC_TS | No | UTC. |

### permissions
| Field | Type | Null | Rule |
|---|---|---:|---|
| permission_key | TEXT | No | Primary/unique stable key from application catalog. |
| description_key | TEXT | No | Localization resource key. |
| introduced_version | TEXT | No | App permission catalog version. |
| is_deprecated | BOOL | No | Deprecated permissions fail closed; migration policy needed. |

### role_permissions
| Field | Type | Null | Rule |
|---|---|---:|---|
| role_id | ID | No | FK roles. |
| permission_key | TEXT | No | FK permissions. |
| granted_at | UTC_TS | No | UTC. |
| granted_by_user_id | ID | Yes | Null only during trusted bootstrap/system initialization. |

Composite uniqueness: role + permission.

### user_roles
| Field | Type | Null | Rule |
|---|---|---:|---|
| id | ID | No | Primary key. |
| user_id | ID | No | FK users. |
| role_id | ID | No | FK roles. |
| granted_at | UTC_TS | No | UTC. |
| granted_by_user_id | ID | Yes | Bootstrap exception only. |
| grant_reason | TEXT | Yes | Required for privileged direct grant if policy mandates. |
| revoked_at | UTC_TS | Yes | Null means active assignment. |
| revoked_by_user_id | ID | Yes | Required when revoked. |
| revoke_reason | TEXT | Yes | Required when revoked. |

Prevent duplicate active assignment to same user/role. Preserve historical grant/revoke records. Do not hard-delete assignment history.

### sessions
| Field | Type | Null | Rule / sensitivity |
|---|---|---:|---|
| id | ID | No | Primary key. |
| user_id | ID | No | FK users. |
| token_hash | HASH | No | Unique; never persist raw token. |
| client_instance_id | ID | Yes | Required for LAN client session; optional standalone local session. |
| created_at | UTC_TS | No | UTC. |
| last_seen_at | UTC_TS | No | UTC. |
| expires_at | UTC_TS | No | Idle timeout policy is 30 minutes. |
| revoked_at | UTC_TS | Yes | Null while active. |
| revoke_reason_code | TEXT | Yes | Controlled code, no secret. |

Enforce expiry > creation and revoke semantics. Session revocation on password reset, user disable and relevant role changes.

### client_instances (LAN only)
| Field | Type | Null | Rule / sensitivity |
|---|---|---:|---|
| id | ID | No | Primary key. |
| client_label | TEXT | No | Admin-visible name, bounded. |
| credential_fingerprint | HASH | No | Public-key/certificate fingerprint only. |
| protocol_version | TEXT | No | Negotiated API protocol version. |
| paired_at | UTC_TS | No | UTC. |
| paired_by_user_id | ID | No | Approving administrator. |
| revoked_at | UTC_TS | Yes | Revoked identity cannot authenticate. |
| last_seen_at | UTC_TS | Yes | Operational metadata. |

Never store private keys or pairing secret in this row. Certificate lifecycle and key storage design remain separate blockers.

## 4. Customers, devices and repairs

### customers
| Field | Type | Null | Rule / sensitivity |
|---|---|---:|---|
| id | ID | No | Primary key. |
| customer_number | TEXT | Yes | Optional unique human-readable identifier. |
| display_name | TEXT | No | Required. |
| notes | TEXT | Yes | Warn users not to enter passwords or sensitive details. |
| created_at / updated_at | UTC_TS | No | UTC. |
| archived_at | UTC_TS | Yes | Archive rather than destructive delete when referenced. |
| version | INTEGER | No | Optimistic concurrency. |

### customer_contacts
| Field | Type | Null | Rule / sensitivity |
|---|---|---:|---|
| id | ID | No | Primary key. |
| customer_id | ID | No | FK customers. |
| contact_type | TEXT | No | Allowlist phone/email/other. |
| value_encrypted_or_protected | TEXT/BLOB | No | Protection and search strategy require privacy/security design. |
| normalized_search_token | HASH/TEXT | Yes | Avoid plaintext indexing of sensitive contact values; keyed token design requires key lifecycle. |
| is_primary | BOOL | No | At most one primary per contact type/customer. |
| consent_or_source | TEXT | Yes | Define lawful purpose and retention. |
| created_at | UTC_TS | No | UTC. |

### customer_devices
| Field | Type | Null | Rule / sensitivity |
|---|---|---:|---|
| id | ID | No | Primary key. |
| customer_id | ID | Yes | FK customers; optional for walk-in/unlinked device. |
| manufacturer | TEXT | Yes | Bounded. |
| model_name | TEXT | No | Required for repair intake where known. |
| serial_or_imei_protected | TEXT/BLOB | Yes | Sensitive; minimize and permission-gate. |
| device_description | TEXT | Yes | Non-secret descriptive details only. |
| created_at / updated_at | UTC_TS | No | UTC. |
| archived_at | UTC_TS | Yes | Retention policy required. |

Do not store device unlock passcodes in this table.

### repair_tickets
| Field | Type | Null | Rule |
|---|---|---:|---|
| id | ID | No | Primary key. |
| ticket_number | TEXT | No | Unique, never reused. |
| customer_id | ID | Yes | FK customers; walk-in may be unlinked. |
| customer_snapshot | JSON/TEXT | No | Minimal immutable intake identity snapshot. |
| customer_device_id | ID | Yes | FK customer_devices. |
| device_snapshot | JSON/TEXT | No | Model/condition snapshot; restricted identifiers excluded unless essential. |
| reported_fault | TEXT | No | Required bounded description. |
| intake_condition | TEXT | No | Structured checklist/version plus notes. |
| accessories_received | JSON/TEXT | No | Validated list; no arbitrary payload. |
| state | TEXT | No | State key from approved state machine. |
| priority | TEXT | No | Controlled key. |
| assigned_technician_user_id | ID | Yes | FK users; permission-checked. |
| promised_at | UTC_TS | Yes | UTC. |
| received_at | UTC_TS | No | UTC. |
| delivered_at / cancelled_at | UTC_TS | Yes | Consistency with state transitions. |
| version | INTEGER | No | Increment every state-changing update. |
| created_by_user_id | ID | No | FK users. |
| created_at / updated_at | UTC_TS | No | UTC. |

### repair_quote_revisions
| Field | Type | Null | Rule |
|---|---|---:|---|
| id | ID | No | Primary key. |
| repair_ticket_id | ID | No | FK repair_tickets. |
| revision_number | INTEGER | No | Unique per ticket, starts at 1. |
| content_hash | HASH | No | Hash of canonical immutable quote content. |
| subtotal_minor / discount_minor / tax_minor / total_minor | MONEY_MINOR | No | Currency and rounding policy must be approved. |
| currency_code | TEXT | No | DZD for V1.0. |
| valid_until | UTC_TS | Yes | Optional quote expiry. |
| created_by_user_id | ID | No | FK users. |
| created_at | UTC_TS | No | UTC. |

### repair_quote_lines
| Field | Type | Null | Rule |
|---|---|---:|---|
| id | ID | No | Primary key. |
| quote_revision_id | ID | No | FK revision. |
| line_type | TEXT | No | labor/part/other controlled type. |
| description_snapshot | TEXT | No | Immutable description. |
| product_id | ID | Yes | Optional FK products. |
| quantity_scaled | QTY_SCALED | No | Scale/unit snapshot required. |
| unit_price_minor | MONEY_MINOR | No | Integer. |
| discount_minor | MONEY_MINOR | No | Nonnegative and bounded by policy. |
| tax_code_snapshot | TEXT | Yes | Tax policy pending. |
| line_total_minor | MONEY_MINOR | No | Calculated by service; verified on posting. |

### repair_approvals
| Field | Type | Null | Rule |
|---|---|---:|---|
| id | ID | No | Primary key. |
| quote_revision_id | ID | No | FK exact revision. |
| quote_content_hash | HASH | No | Must match revision hash. |
| approval_method | TEXT | No | Controlled: in-person/recorded-contact/other. |
| approved_by_name_snapshot | TEXT | Yes | External customer identity snapshot if appropriate. |
| recorded_by_user_id | ID | No | Employee who recorded approval. |
| approved_at | UTC_TS | No | UTC. |
| evidence_reference | TEXT | Yes | Controlled secure evidence reference, not arbitrary path. |

## 5. Catalog, inventory and procurement

### products
| Field | Type | Null | Rule |
|---|---|---:|---|
| id | ID | No | Primary key. |
| category_id | ID | No | FK product_categories. |
| sku | TEXT | No | Unique shop SKU. |
| name | TEXT | No | Required. |
| description | TEXT | Yes | Optional. |
| base_unit_code | TEXT | No | Controlled unit catalogue. |
| quantity_scale | INTEGER | No | Positive immutable scale for posted history; policy pending. |
| tracking_mode | TEXT | No | bulk or serialized. |
| reorder_point_scaled | QTY_SCALED | Yes | Same unit/scale as product. |
| is_active | BOOL | No | Discontinued products remain in history. |
| version | INTEGER | No | Optimistic concurrency. |
| created_at / updated_at | UTC_TS | No | UTC. |

### product_barcodes
| Field | Type | Null | Rule |
|---|---|---:|---|
| id | ID | No | Primary key. |
| product_id | ID | No | FK products. |
| barcode_value | TEXT | No | Exact normalized scan value. |
| barcode_type | TEXT | Yes | EAN/UPC/QR/internal/other. |
| is_primary | BOOL | No | One primary per product where used. |
| created_at | UTC_TS | No | UTC. |

Barcode uniqueness scope and allowance for supplier barcodes shared by product variants must be decided.

### product_serial_units
| Field | Type | Null | Rule / sensitivity |
|---|---|---:|---|
| id | ID | No | Primary key. |
| product_id | ID | No | FK serialized product. |
| serial_identifier_protected | TEXT/BLOB | No | Sensitive identifier; access controlled. |
| status | TEXT | No | in_stock/reserved/sold/repair/quarantine/returned/scrapped. |
| acquisition_cost_minor | MONEY_MINOR | Yes | Cost-sensitive permission. |
| created_at / updated_at | UTC_TS | No | UTC. |

### stock_locations
| Field | Type | Null | Rule |
|---|---|---:|---|
| id | ID | No | Primary key. |
| location_code | TEXT | No | Unique short code. |
| display_name | TEXT | No | Required. |
| is_active | BOOL | No | Historical movements remain. |

### stock_movements
| Field | Type | Null | Rule |
|---|---|---:|---|
| id | ID | No | Primary key. |
| product_id | ID | No | FK products. |
| serial_unit_id | ID | Yes | Required for serialized unit movement. |
| location_id | ID | Yes | Null only if location model explicitly permits. |
| movement_type | TEXT | No | Controlled immutable movement type. |
| quantity_scaled | QTY_SCALED | No | Signed; unit/scale snapshot. |
| unit_code_snapshot | TEXT | No | Base unit at posting. |
| source_type | TEXT | No | Controlled source discriminator. |
| source_id | ID | No | Source document/entity ID. |
| reversal_of_movement_id | ID | Yes | FK stock_movements; reversal rules. |
| unit_cost_minor | MONEY_MINOR | Yes | Costing policy and access control. |
| actor_user_id | ID | No | FK users. |
| reason_code / reason_text | TEXT | Yes | Required for adjustment/exception. |
| occurred_at | UTC_TS | No | UTC. |
| created_at | UTC_TS | No | UTC. |

No update/delete after posting. Enforce nonzero quantity and valid sign/type combinations. Source references require service-level integrity because source_type/source_id is polymorphic.

### stock_reservations
| Field | Type | Null | Rule |
|---|---|---:|---|
| id | ID | No | Primary key. |
| product_id | ID | No | FK products. |
| location_id | ID | Yes | Location scope. |
| source_type / source_id | TEXT / ID | No | Repair or pending sale source. |
| quantity_scaled | QTY_SCALED | No | Positive quantity. |
| status | TEXT | No | active/released/consumed/expired. |
| expires_at | UTC_TS | Yes | Required for expiring reservations. |
| created_at / released_at | UTC_TS | No/Yes | UTC. |

### suppliers, purchase_orders and goods_receipts
- `suppliers`: `id ID NOT NULL`, `display_name TEXT NOT NULL`, optional protected contact fields, optional supplier reference, `is_active BOOL NOT NULL`, timestamps and version. Do not store supplier credentials.
- `purchase_orders`: `id ID NOT NULL`, unique `order_number TEXT NOT NULL`, `supplier_id ID NOT NULL`, immutable supplier snapshot, controlled status, currency, subtotal/discount/tax/total minor units, created/approved/closed timestamps, creator and version.
- `purchase_order_lines`: order FK, product FK, description/SKU snapshot, ordered quantity scaled, received quantity projection, unit cost minor, currency and line total.
- `goods_receipts`: receipt number, purchase order FK, supplier snapshot, status, received timestamp, receiver, discrepancy summary and version.
- `goods_receipt_lines`: receipt FK, order line FK, actual quantity, accepted/quarantined/rejected quantities, serial-unit references and cost snapshot. Posting receipt creates stock movements atomically.
- `supplier_returns` and lines: supplier, original receipt/order reference, returned quantities, condition/disposition, reason, reversal movement references and audit attribution.

## 6. POS, payment, cash and issued documents

### sales and sale_lines
- `sales`: ID, unique sale number, optional customer FK and customer snapshot, status, currency, subtotal/discount/tax/total minor units, cashier, cash session, created/posted/voided timestamps, version and idempotency reference.
- `sale_lines`: sale FK, product FK nullable for service/miscellaneous lines under policy, product/SKU/description snapshot, optional serial-unit FK and serial snapshot, quantity/unit snapshot, unit price/discount/tax/line total minor units.
- Draft lines may be edited; posted lines are immutable.

### payments and payment_allocations
- `payments`: ID, payment method key, amount minor, currency, provider/reference token (not full card data), status, received timestamp, actor and external reconciliation reference.
- `payment_allocations`: payment FK, target document/sale/repair reference, allocated amount minor, allocation timestamp, actor. Allocation sum cannot exceed captured payment.
- Do not store PAN, CVV, PIN or online banking credentials.

### refunds and refund_lines
- `refunds`: ID, original sale FK, refund number, status, total minor, method, reason, actor, timestamp and idempotency reference.
- `refund_lines`: refund FK, original sale line FK, quantity, amount minor, condition/disposition and stock movement reference.
- Enforce cumulative refundable amount/quantity against original posted sale and previous refunds.

### cash_sessions, cash_movements and cash_counts
- `cash_sessions`: ID, terminal/drawer identity, opened by, opened at, opening float minor, currency, status, closed at/by and version.
- `cash_movements`: ID, session FK, movement type, signed amount minor, source type/ID, reason, actor and timestamp.
- `cash_counts`: ID, session FK, count event number, expected amount minor, counted amount minor, variance minor, counted by, approved by where required, timestamp.
- Session uniqueness policy (per terminal/drawer/employee) remains unresolved. Non-cash tenders do not affect physical drawer amount.

### document_series and issued_documents
- `document_series`: ID, document type, prefix, effective start/end, next sequence, active status and configuration version.
- `issued_documents`: ID, series FK, sequence, rendered document number, source type/ID, immutable shop/customer/document snapshot, currency, totals, issue timestamp, status and void event reference.
- `issued_document_lines`: issued document FK, line number, description, quantity/unit, unit price, discount, tax snapshot and total minor units.
- `document_events`: issue/void/reprint/credit event, actor, timestamp, reason and linked document.
- Sequence gaps and legal numbering constraints must be resolved with local accounting review before implementation.

## 7. Audit, idempotency, backup and attachments

### audit_events
| Field | Type | Null | Rule |
|---|---|---:|---|
| id | ID | No | Primary key. |
| sequence_number | INTEGER | No | Monotonic within defined audit stream. |
| actor_user_id | ID | Yes | Null only for system/bootstrap events. |
| actor_snapshot | TEXT/JSON | No | Preserve attribution after account changes. |
| action_key | TEXT | No | Stable event key. |
| target_type | TEXT | No | Controlled domain type. |
| target_id | ID | Yes | Null for global events. |
| occurred_at | UTC_TS | No | UTC. |
| correlation_id | ID | No | Cross-service request correlation. |
| outcome | TEXT | No | success/denied/failure controlled value. |
| change_summary | JSON/TEXT | Yes | Minimal allowlisted diff, secret-redacted. |
| previous_event_hash / event_hash | HASH | Yes | Only after integrity-chain design is approved. |

### idempotency_records
- Fields: ID, client identity scope, actor ID, operation key, idempotency key, canonical request hash, outcome status, safe response reference/payload, created/expiry timestamps.
- Unique scope across client/actor/operation/key. Same key + same hash replays original result; same key + different hash returns conflict.
- Response payload must not include secrets or sensitive personal data. Retention must exceed supported retry window.

### backup_catalog
- Fields: ID, opaque backup ID, format version, app version, schema version, created timestamp, destination class, archive size, manifest hash, verification status/time, retention classification.
- Never store recovery password, derived key or database encryption key. Do not make backup catalog the only source of truth for actual archive integrity.

### attachment_metadata
- Fields: ID, owner type/ID, opaque storage object key, content hash, media type, byte size, created by/at, scan status and retention class.
- Never accept a client-supplied absolute path. Validate file signatures, type allowlist and size; define malware scanning and backup behavior.

## 8. Sensitive-data classification

| Classification | Examples | Required handling |
|---|---|---|
| Public operational | product display name, category, non-sensitive SKU | Role-appropriate access. |
| Internal business | prices, costs, stock levels, supplier terms | Permission checks; restrict cost/margin. |
| Personal data | customer name/contact, repair notes | Minimize, access log where appropriate, retention policy. |
| High sensitivity | IMEI/serial, session token, password verifier, certificate/private-key material, recovery secrets | Minimize; mask; protect at rest/in transit; never log/export by default. |
| Cryptographic secrets | DB key, backup recovery password, private keys | OS credential store or dedicated secret handling only; never ordinary DB columns. |

## 9. Mandatory unresolved choices before DDL

1. ID representation and canonical UTC timestamp representation.
2. Contact/IMEI/serial protection and search strategy, including key rotation and deletion.
3. Quantity scale, units and conversion rules.
4. Money rounding, discounts, taxes and document numbering.
5. Stock location scope and negative-stock exception policy.
6. Costing and valuation method.
7. Cash session ownership and terminal/drawer concurrency.
8. Customer retention/anonymization and attachment retention.
9. Audit chain construction, key custody, export and retention.
10. Idempotency response storage and retention.
11. Super Admin recovery and uniqueness enforcement details.
12. Migration preflight/maintenance lock and upgrade recovery.

## 10. Review conclusion

This draft is detailed enough to expose missing decisions but is not yet a migration-ready schema. Several proposed fields deliberately identify unresolved security or accounting policy rather than inventing defaults. The next review should reconcile this dictionary against actual screen workflows and produce the final decision register. Only after that should an explicit schema implementation proposal be presented for separate approval.
