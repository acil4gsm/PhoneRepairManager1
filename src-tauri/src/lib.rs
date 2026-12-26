mod app_error;
pub mod auth;
mod auth_service;
mod backup;
mod backup_automation;
pub mod backup_recovery;
mod commands;
#[rustfmt::skip]
mod finance;
mod dashboard;
mod database;
mod key_manager;
mod lifecycle;
mod process_lock;
#[rustfmt::skip]
mod purchasing;
mod startup;
#[rustfmt::skip]
mod supplier_credit_notes;
mod supplier_credit_allocations;

use startup::{AppStartupState, StartupErrorCode};
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::default()
                .level(if cfg!(debug_assertions) {
                    log::LevelFilter::Info
                } else {
                    log::LevelFilter::Error
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            commands::get_database_health,
            dashboard::get_dashboard_summary,
            commands::get_startup_status,
            commands::get_auth_setup_status,
            commands::bootstrap_super_admin,
            commands::login,
            commands::logout,
            commands::get_current_session,
            commands::list_employees,
            commands::list_audit_events,
            commands::create_employee,
            commands::set_employee_active,
            commands::reset_employee_password,
            commands::set_employee_roles,
            commands::create_backup,
            commands::create_automatic_backup,
            commands::get_automatic_backup_external_directory,
            commands::set_automatic_backup_external_directory,
            commands::validate_backup,
            commands::stage_backup_restore,
            commands::get_automatic_backup_setup_status,
            commands::begin_automatic_backup_setup,
            commands::confirm_automatic_backup_setup,
            commands::list_customers,
            commands::get_customer,
            commands::create_customer,
            commands::update_customer,
            commands::archive_customer,
            commands::list_devices,
            commands::create_device,
            commands::update_device,
            commands::list_repair_orders,
            commands::create_repair_order,
            commands::update_repair_details,
            commands::transition_repair_status,
            commands::list_inventory_items,
            commands::create_inventory_item,
            commands::update_inventory_item,
            commands::set_inventory_item_active,
            commands::record_inventory_movement,
            commands::consume_repair_part,
            commands::list_repair_part_usage,
            commands::list_inventory_movements,
            purchasing::list_suppliers,
            purchasing::create_supplier,
            purchasing::update_supplier,
            purchasing::set_supplier_active,
            purchasing::create_purchase_order,
            purchasing::update_purchase_order,
            purchasing::list_purchase_orders,
            purchasing::place_purchase_order,
            purchasing::create_purchase_receipt,
            purchasing::update_purchase_receipt,
            purchasing::list_purchase_receipts,
            purchasing::post_purchase_receipt,
            purchasing::cancel_purchase_order,
            purchasing::cancel_purchase_receipt,
            purchasing::create_supplier_return,
            purchasing::update_supplier_return,
            purchasing::list_supplier_returns,
            purchasing::post_supplier_return,
            purchasing::cancel_supplier_return,
            purchasing::adjust_purchase_order_line_quantity,
            finance::post_pos_sale,
            finance::list_invoices,
            finance::record_payment,
            finance::open_cash_register,
            finance::get_open_cash_register,
            finance::close_cash_register,
            finance::create_expense,
            finance::create_fx_rate,
            finance::get_finance_summary,
            finance::create_supplier_bill,
            finance::list_supplier_billable_receipt_lines,
            supplier_credit_notes::list_supplier_credit_notes,
            supplier_credit_notes::list_supplier_credit_note_bill_lines,
            supplier_credit_notes::create_supplier_credit_note,
            supplier_credit_notes::post_supplier_credit_note,
            supplier_credit_notes::cancel_supplier_credit_note,
            supplier_credit_allocations::apply_supplier_credit_to_bill,
            supplier_credit_allocations::list_supplier_credit_balances,
            finance::record_supplier_payment,
            finance::create_credit_note,
            finance::record_payment_refund,
            finance::create_daily_closing,
            finance::list_supplier_bills,
            finance::list_invoice_lines,
            finance::list_payments,
            finance::allocate_customer_credit,
            finance::list_fx_rates,
            finance::list_unreconciled_bank_transactions,
            finance::create_bank_reconciliation,
            finance::list_bank_reconciliations,
            finance::get_finance_report
        ]);

    #[cfg(feature = "wdio")]
    let builder = builder.plugin(tauri_plugin_wdio::init());

    let builder = builder.setup(|app| {
            // Always register a startup state so initialization failures can be
            // rendered by the frontend instead of aborting Tauri setup.
            let startup_state = match app.path().app_data_dir() {
                Ok(app_data_dir) => match std::fs::create_dir_all(&app_data_dir) {
                    Ok(()) => {
                        let database_path = app_data_dir.join("phone_repair_manager.db");

                        match tauri::async_runtime::block_on(database::DatabaseState::initialize(
                            &database_path,
                        )) {
                            Ok(database) => AppStartupState::ready(database),
                            Err(error) => {
                                let error_code = startup::classify_database_error(error.as_ref());
                                log::error!(
                                    "database initialization failed ({error_code:?}): {error}"
                                );
                                AppStartupState::failed_with_database_path(
                                    error_code,
                                    database_path,
                                )
                            }
                        }
                    }
                    Err(error) => {
                        log::error!("application data directory could not be created: {error}");
                        AppStartupState::failed(StartupErrorCode::AppDataUnavailable)
                    }
                },
                Err(error) => {
                    log::error!("application data directory could not be resolved: {error}");
                    AppStartupState::failed(StartupErrorCode::AppDataUnavailable)
                }
            };

            app.manage(startup_state);
            app.manage(backup_recovery::RecoverySetupState::default());
            if app.state::<AppStartupState>().database().is_some()
                && let Ok(app_data_dir) = app.path().app_data_dir()
            {
                backup_automation::start(app.handle().clone(), app_data_dir);
            }
            Ok(())
        });

    // A runtime/plugin construction failure can occur before a frontend window
    // exists. Log it and exit cleanly rather than panicking with expect().
    let app = match builder.build(tauri::generate_context!()) {
        Ok(app) => app,
        Err(error) => {
            log::error!("Tauri application construction failed: {error}");
            return;
        }
    };

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            let startup_state = app_handle.state::<AppStartupState>();
            if let Some(database) = startup_state.database() {
                tauri::async_runtime::block_on(database.shutdown());
            }
        }
    });
}
