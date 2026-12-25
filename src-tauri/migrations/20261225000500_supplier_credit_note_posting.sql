-- Supplier credit-note posting account for amounts already paid to suppliers.
-- Credit notes never rewrite or refund historical supplier-payment allocations.
PRAGMA foreign_keys = ON;

INSERT OR IGNORE INTO financial_accounts(id,code,name_key,account_type,normal_side,is_active)
VALUES('20000000-0000-4000-8000-000000000013','1300','finance.account.supplier_credits','asset','debit',1);

UPDATE app_info SET schema_version=18 WHERE id=1;
