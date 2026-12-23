# Authentication and RBAC schema — Migration 002

Status: implementation draft on `feature/auth-rbac-migration-002`.

## Scope

Migration `20261223000200_auth_rbac.sql` adds only the authentication and authorization foundation:

- `users`
- `roles`
- `permissions`
- `user_roles`
- `role_permissions`
- `sessions`
- `login_attempts`
- `audit_events`

It seeds seven assignable shop roles and a stable permission catalogue. The protected Super Admin is a user identity flag, not an assignable role.

## Security invariants

1. Usernames are stored both as entered and in a normalized lowercase ASCII lookup form. Rust must normalize before insert and lookup.
2. Password storage accepts only an Argon2id PHC string. Password hashing and verification belong in Rust; SQL never receives plaintext passwords.
3. Session tokens are generated randomly in Rust. Only a lowercase hexadecimal SHA-256 token hash is persisted.
4. V1.0 permits at most one Super Admin identity. The database prevents deletion, demotion, or deactivation/archive of the last active Super Admin.
5. Audit events are append-only. Corrections are represented by new events.
6. Foreign keys use restrictive deletion for identity and role assignments. User removal is an archive/disable workflow, not a destructive delete.
7. Permission codes are stable API identifiers. UI labels are localization keys and must not be used as authorization identifiers.
8. Every protected Tauri command must authorize in Rust. Hiding a button in the frontend is not authorization.

## First-run bootstrap contract

The first Super Admin must be created exactly once by a dedicated Rust setup operation:

- Acquire the database write transaction using an immediate write lock.
- Confirm that no user exists.
- Hash the supplied password with Argon2id in Rust.
- Insert the single Super Admin and its administrator role assignment in the same transaction.
- Write a setup-completed audit event in that transaction.
- Commit only after every step succeeds.

The setup operation must not accept a request after the first user exists. It must never expose a reusable setup secret or a password hash to the frontend.

## Session contract

- Generate at least 256 bits of cryptographically secure random token material in Rust.
- Return the raw token only to the current application process/client boundary; persist only its SHA-256 digest.
- Enforce 30-minute idle timeout in the Rust session service using UTC timestamps.
- Revoke sessions after password changes, account disablement, or explicit logout.
- Application restart requires authentication again unless a separately approved secure session-resume design is implemented.
- Never store the raw session token in browser localStorage.

## Migration and data safety

- This migration is additive and does not alter the existing SQLCipher key or read/write customer business data.
- SQLx migration execution is still automatic in the current startup implementation. Therefore, the migration will be applied to an application database the next time that build starts; this branch has not opened or migrated any user database.
- Before a production rollout, test the migration on disposable copies of each supported prior schema and verify backup/restore.
- Do not manually edit `_sqlx_migrations` or `app_info` to simulate migration success.

## Not implemented by this migration

This change does not yet implement login commands, Argon2id runtime hashing, session issuance/validation, permission enforcement, account-management UI, password reset, or audit-event writing services. Those are the next Rust implementation slice and must be tested before the application can be considered to have authentication.

## Isolated tests

`src-tauri/tests/auth_rbac_migration.rs` applies bundled migrations to an in-memory SQLite database and checks:

- migration application and schema version;
- seeded role and permission counts;
- normalized username uniqueness;
- the single protected Super Admin invariant;
- append-only audit event triggers.

These tests do not access the user's encrypted database or OS credential store.
