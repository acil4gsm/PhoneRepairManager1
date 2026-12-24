-- Add a dedicated cash over/short contra-expense account for counted cash differences.
INSERT OR IGNORE INTO financial_accounts(id,code,name_key,account_type,normal_side)
VALUES('20000000-0000-4000-8000-000000000013','6200','finance.account.cash_over_short','expense','debit');
UPDATE app_info SET schema_version=12 WHERE id=1;
