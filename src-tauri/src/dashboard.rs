use serde::Serialize;
use sqlx::Row;
use tauri::State;
use zeroize::Zeroizing;

use crate::{app_error::AppError, auth_service, startup::AppStartupState};

#[derive(Debug, Clone, Serialize)]
pub struct DashboardRecentRepair {
    pub id: String,
    pub job_number: String,
    pub customer_name: String,
    pub device_label: String,
    pub problem_description: String,
    pub status: String,
    pub amount_minor: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DashboardWeekdayActivity {
    pub weekday: String,
    pub repair_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DashboardMonthRevenue {
    pub month: String,
    pub revenue_base_minor: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DashboardSummary {
    pub repairs_total: Option<i64>,
    pub repairs_in_progress: Option<i64>,
    pub repairs_ready: Option<i64>,
    pub pending_diagnoses: Option<i64>,
    pub completed_today: Option<i64>,
    pub total_customers: Option<i64>,
    pub low_stock_items: Option<i64>,
    pub total_sales_base_minor: Option<i64>,
    pub recent_repairs: Vec<DashboardRecentRepair>,
    pub weekly_activity: Vec<DashboardWeekdayActivity>,
    pub monthly_revenue: Vec<DashboardMonthRevenue>,
}

/// Aggregated dashboard data. Each domain is independently permission-checked;
/// callers cannot obtain a domain by merely setting its include flag.
#[tauri::command]
pub async fn get_dashboard_summary(
    startup: State<'_, AppStartupState>,
    token: String,
    include_repairs: bool,
    include_customers: bool,
    include_inventory: bool,
    include_finance: bool,
) -> Result<DashboardSummary, AppError> {
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;

    let mut summary = DashboardSummary {
        repairs_total: None,
        repairs_in_progress: None,
        repairs_ready: None,
        pending_diagnoses: None,
        completed_today: None,
        total_customers: None,
        low_stock_items: None,
        total_sales_base_minor: None,
        recent_repairs: Vec::new(),
        weekly_activity: Vec::new(),
        monthly_revenue: Vec::new(),
    };

    if include_repairs {
        auth_service::require_permission(operation.connection(), &token, "repairs.read")
            .await
            .map_err(AppError::from_auth)?;

        let counts = sqlx::query(
            "SELECT COUNT(*) AS total, SUM(CASE WHEN status IN ('diagnosing','waiting_parts','in_repair') THEN 1 ELSE 0 END) AS in_progress, SUM(CASE WHEN status='ready' THEN 1 ELSE 0 END) AS ready, SUM(CASE WHEN status IN ('received','diagnosing') THEN 1 ELSE 0 END) AS pending_diagnoses, SUM(CASE WHEN (status='ready' AND date(completed_at_utc,'localtime')=date('now','localtime')) OR (status='delivered' AND date(delivered_at_utc,'localtime')=date('now','localtime')) THEN 1 ELSE 0 END) AS completed_today FROM repair_orders",
        )
        .fetch_one(operation.connection())
        .await?;
        summary.repairs_total = Some(counts.try_get("total")?);
        summary.repairs_in_progress = Some(
            counts
                .try_get::<Option<i64>, _>("in_progress")?
                .unwrap_or(0),
        );
        summary.repairs_ready = Some(counts.try_get::<Option<i64>, _>("ready")?.unwrap_or(0));
        summary.pending_diagnoses = Some(
            counts
                .try_get::<Option<i64>, _>("pending_diagnoses")?
                .unwrap_or(0),
        );
        summary.completed_today = Some(
            counts
                .try_get::<Option<i64>, _>("completed_today")?
                .unwrap_or(0),
        );

        let recent = sqlx::query(
            "SELECT r.id, r.job_number, c.full_name AS customer_name, d.brand || ' ' || d.model AS device_label, r.problem_description, r.status, COALESCE(r.final_cost_minor,r.estimated_cost_minor) AS amount_minor FROM repair_orders r JOIN customers c ON c.id=r.customer_id JOIN devices d ON d.id=r.device_id ORDER BY r.received_at_utc DESC LIMIT 8",
        )
        .fetch_all(operation.connection())
        .await?;
        summary.recent_repairs = recent
            .into_iter()
            .map(|row| {
                Ok(DashboardRecentRepair {
                    id: row.try_get("id")?,
                    job_number: row.try_get("job_number")?,
                    customer_name: row.try_get("customer_name")?,
                    device_label: row.try_get("device_label")?,
                    problem_description: row.try_get("problem_description")?,
                    status: row.try_get("status")?,
                    amount_minor: row.try_get("amount_minor")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;

        let activity = sqlx::query(
            "SELECT strftime('%w',received_at_utc,'localtime') AS weekday, COUNT(*) AS repair_count FROM repair_orders WHERE date(received_at_utc,'localtime') >= date('now','localtime','-6 days') GROUP BY strftime('%w',received_at_utc,'localtime')",
        )
        .fetch_all(operation.connection())
        .await?;
        summary.weekly_activity = activity
            .into_iter()
            .map(|row| {
                Ok(DashboardWeekdayActivity {
                    weekday: row.try_get("weekday")?,
                    repair_count: row.try_get("repair_count")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;
    }

    if include_customers {
        auth_service::require_permission(operation.connection(), &token, "customers.read")
            .await
            .map_err(AppError::from_auth)?;
        summary.total_customers = Some(
            sqlx::query_scalar("SELECT COUNT(*) FROM customers WHERE is_archived=0")
                .fetch_one(operation.connection())
                .await?,
        );
    }

    if include_inventory {
        auth_service::require_permission(operation.connection(), &token, "inventory.read")
            .await
            .map_err(AppError::from_auth)?;
        summary.low_stock_items = Some(
            sqlx::query_scalar(
                "SELECT COUNT(*) FROM inventory_items WHERE is_active=1 AND quantity_on_hand<=reorder_level",
            )
            .fetch_one(operation.connection())
            .await?,
        );
    }

    if include_finance {
        auth_service::require_permission(operation.connection(), &token, "reports.read")
            .await
            .map_err(AppError::from_auth)?;
        summary.total_sales_base_minor = Some(
            sqlx::query_scalar(
                "SELECT COALESCE(SUM(base_total_minor),0) FROM sales WHERE status='posted'",
            )
            .fetch_one(operation.connection())
            .await?,
        );
        let revenue = sqlx::query(
            "SELECT strftime('%Y-%m',created_at_utc,'localtime') AS month, SUM(base_total_minor) AS revenue_base_minor FROM sales WHERE status='posted' AND date(created_at_utc,'localtime') >= date('now','localtime','start of month','-6 months') GROUP BY strftime('%Y-%m',created_at_utc,'localtime') ORDER BY month",
        )
        .fetch_all(operation.connection())
        .await?;
        summary.monthly_revenue = revenue
            .into_iter()
            .map(|row| {
                Ok(DashboardMonthRevenue {
                    month: row.try_get("month")?,
                    revenue_base_minor: row.try_get("revenue_base_minor")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;
    }

    Ok(summary)
}
