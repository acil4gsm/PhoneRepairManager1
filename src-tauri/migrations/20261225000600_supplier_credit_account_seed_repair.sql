-- Ensure the supplier-credit asset account exists even when an earlier seed
-- occupied the proposed row identifier or account code.
PRAGMA foreign_keys = ON;

INSERT INTO financial_accounts(id,code,name_key,account_type,normal_side,is_active)
VALUES('20000000-0000-4000-8000-000000000014','1300','finance.account.supplier_credits','asset','debit',1)
ON CONFLICT(code) DO UPDATE SET
  name_key=excluded.name_key,
  account_type=excluded.account_type,
  normal_side=excluded.normal_side,
  is_active=1;

UPDATE app_info SET schema_version=19 WHERE id=1;
