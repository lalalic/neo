//! Keep startup/restart and authorized-refresh behavior in storage transactions.
use crate::{api, json_rows, worker, StoreError};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::Value;
type Result<T> = std::result::Result<T, worker::WorkerError>;

fn active(tx: &Transaction<'_>) -> Result<Vec<Value>> {
    Ok(json_rows(
        tx,
        "SELECT payload FROM seats WHERE source='dot-worker' AND state NOT IN ('closed','candidate','failed-candidate') ORDER BY ordinal",
        None,
    )?)
}
fn save(tx: &Transaction<'_>, seat: &Value) -> Result<()> {
    tx.execute(
        "UPDATE seats SET state=?1,payload=?2 WHERE seat_id=?3",
        params![
            seat["state"].as_str(),
            serde_json::to_string(seat)?,
            seat["id"].as_str()
        ],
    )?;
    Ok(())
}

/// Restore the legacy rule: transports do not survive process restart, but
/// the exact worker identity, question, and answer must remain recoverable.
pub fn reconnect(db: &mut Connection) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for mut seat in active(&tx)? {
        let before = seat.clone();
        if !seat["pending"].is_null() {
            let id = seat["pending"]["id"].as_str().ok_or_else(|| {
                StoreError::Invalid("invalid saved pending question identity".into())
            })?;
            let raw: Option<String> = tx
                .query_row(
                    "SELECT payload FROM questions WHERE seat_id=?1 AND id=?2",
                    params![seat["id"].as_str(), id],
                    |r| r.get(0),
                )
                .optional()?;
            let raw =
                raw.ok_or_else(|| StoreError::Invalid("saved pending question not found".into()))?;
            let question: Value = serde_json::from_str(&raw)?;
            if !seat["pending"]["result"].is_null() && question["result"].is_null() {
                tx.execute(
                    "UPDATE questions SET payload=?1 WHERE seat_id=?2 AND id=?3",
                    params![
                        serde_json::to_string(&seat["pending"])?,
                        seat["id"].as_str(),
                        id
                    ],
                )?;
            } else {
                seat["pending"] = question;
            }
            if seat["pending"]["status"] == "waiting" {
                seat["run"]["durable"] = true.into();
            }
        }
        if matches!(seat["state"].as_str(), Some("waiting" | "working")) {
            seat["state"] = "disconnected".into();
        }
        if seat != before {
            save(&tx, &seat)?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Enforce expiration before processing an authorized request, never expire
/// a durable question or turn a transport loss into an owner close.
pub fn refresh(db: &mut Connection, at: i64) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for mut seat in active(&tx)? {
        let before = seat.clone();
        if matches!(seat["state"].as_str(), Some("starting" | "resuming"))
            && seat["startBy"].as_i64().is_some_and(|t| t <= at)
        {
            if seat["resume"]["phase"] == "claimed" {
                seat["resume"]["phase"] = "ended-before-ack".into();
            }
            seat["state"] = "stopped".into();
        }
        if worker::expired(&seat, at)
            && !matches!(
                seat["state"].as_str(),
                Some("timed-out" | "closing" | "replacing" | "resuming")
            )
            && seat["pending"]["status"] != "waiting"
        {
            seat["state"] = "stopped".into();
        }
        if seat != before {
            save(&tx, &seat)?;
        }
    }
    api::sweep_runtime(&tx, at)?;
    tx.commit()?;
    Ok(())
}
