//! A slot-range **partitioned** Postgres implementation of [`TransferStore`]
//! (feature `postgres`).
//!
//! Demonstrates horizontal data partitioning (guideline: partitioning &
//! sharding): `transfers` is `PARTITION BY RANGE (slot)`, so old slot ranges
//! can be detached/archived independently and writes spread across partitions.
//! Queries use **runtime** `sqlx` (not the compile-time macros), so the crate
//! builds without a live `DATABASE_URL`.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};

use walletlens_core::{PortError, TransferStore};
use walletlens_types::{IntelligenceStats, TokenMint, TransferEvent, WalletAddress};

/// Embedded schema: a partitioned parent table plus a starter partition.
const SCHEMA_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS transfers (
    seq          BIGSERIAL    NOT NULL,
    signature    TEXT         NOT NULL,
    slot         BIGINT       NOT NULL,
    source       TEXT         NOT NULL,
    destination  TEXT         NOT NULL,
    mint         TEXT         NOT NULL,
    amount       TEXT         NOT NULL,
    observed_at  TIMESTAMPTZ  NOT NULL,
    PRIMARY KEY (slot, signature, source, destination)
) PARTITION BY RANGE (slot);

CREATE TABLE IF NOT EXISTS transfers_p0 PARTITION OF transfers
    FOR VALUES FROM (0) TO (1000000);

CREATE INDEX IF NOT EXISTS transfers_source_idx ON transfers (source);
CREATE INDEX IF NOT EXISTS transfers_destination_idx ON transfers (destination);
CREATE INDEX IF NOT EXISTS transfers_mint_idx ON transfers (mint);
"#;

/// A partitioned Postgres-backed transfer store.
#[derive(Clone)]
pub struct PgTransferStore {
    pool: PgPool,
}

impl PgTransferStore {
    /// Wrap an existing pool.
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Connect a new pool to `url` with the given pool size.
    ///
    /// # Errors
    /// Propagates any `sqlx` connection error.
    pub async fn connect(url: &str, max_connections: u32) -> Result<Self, sqlx::Error> {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(max_connections)
            .connect(url)
            .await?;
        Ok(Self { pool })
    }

    /// Create the partitioned schema if it does not already exist.
    ///
    /// # Errors
    /// Propagates any `sqlx` execution error.
    pub async fn ensure_schema(&self) -> Result<(), sqlx::Error> {
        sqlx::raw_sql(SCHEMA_DDL).execute(&self.pool).await?;
        Ok(())
    }
}

fn db_err(e: sqlx::Error) -> PortError {
    match e {
        sqlx::Error::PoolTimedOut | sqlx::Error::Io(_) => PortError::Unavailable(e.to_string()),
        other => PortError::Internal(other.to_string()),
    }
}

fn row_to_transfer(row: &sqlx::postgres::PgRow) -> Result<TransferEvent, PortError> {
    let signature: String = row.try_get("signature").map_err(db_err)?;
    let slot: i64 = row.try_get("slot").map_err(db_err)?;
    let source: String = row.try_get("source").map_err(db_err)?;
    let destination: String = row.try_get("destination").map_err(db_err)?;
    let mint: String = row.try_get("mint").map_err(db_err)?;
    let amount: String = row.try_get("amount").map_err(db_err)?;
    let observed_at: DateTime<Utc> = row.try_get("observed_at").map_err(db_err)?;

    let source =
        WalletAddress::parse("source", &source).map_err(|e| PortError::Internal(e.to_string()))?;
    let destination = WalletAddress::parse("destination", &destination)
        .map_err(|e| PortError::Internal(e.to_string()))?;
    let mint = TokenMint::parse(&mint).map_err(|e| PortError::Internal(e.to_string()))?;
    let amount: u64 = amount
        .parse()
        .map_err(|_| PortError::Internal("amount parse error".into()))?;

    TransferEvent::new(
        signature,
        u64::try_from(slot).unwrap_or(0),
        source,
        destination,
        mint,
        amount,
        observed_at,
    )
    .map_err(|e| PortError::Internal(e.to_string()))
}

#[async_trait]
impl TransferStore for PgTransferStore {
    async fn save_transfers(&self, transfers: Vec<TransferEvent>) -> Result<(), PortError> {
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        for t in transfers {
            sqlx::query(
                "INSERT INTO transfers \
                 (signature, slot, source, destination, mint, amount, observed_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7) \
                 ON CONFLICT (slot, signature, source, destination) DO NOTHING",
            )
            .bind(&t.signature)
            .bind(i64::try_from(t.slot).unwrap_or(i64::MAX))
            .bind(t.source.to_base58())
            .bind(t.destination.to_base58())
            .bind(t.mint.to_base58())
            .bind(t.amount.to_string())
            .bind(t.timestamp)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        }
        tx.commit().await.map_err(db_err)?;
        Ok(())
    }

    async fn by_wallet(&self, wallet: &WalletAddress) -> Result<Vec<TransferEvent>, PortError> {
        let key = wallet.to_base58();
        let rows = sqlx::query(
            "SELECT * FROM transfers WHERE source = $1 OR destination = $1 ORDER BY seq",
        )
        .bind(&key)
        .fetch_all(&self.pool)
        .await
        .map_err(db_err)?;
        rows.iter().map(row_to_transfer).collect()
    }

    async fn by_mint(&self, mint: &TokenMint) -> Result<Vec<TransferEvent>, PortError> {
        let key = mint.to_base58();
        let rows = sqlx::query("SELECT * FROM transfers WHERE mint = $1 ORDER BY seq")
            .bind(&key)
            .fetch_all(&self.pool)
            .await
            .map_err(db_err)?;
        rows.iter().map(row_to_transfer).collect()
    }

    async fn recent(&self, limit: usize) -> Result<Vec<TransferEvent>, PortError> {
        let rows = sqlx::query("SELECT * FROM transfers ORDER BY seq DESC LIMIT $1")
            .bind(i64::try_from(limit).unwrap_or(i64::MAX))
            .fetch_all(&self.pool)
            .await
            .map_err(db_err)?;
        rows.iter().map(row_to_transfer).collect()
    }

    async fn all(&self) -> Result<Vec<TransferEvent>, PortError> {
        let rows = sqlx::query("SELECT * FROM transfers ORDER BY seq")
            .fetch_all(&self.pool)
            .await
            .map_err(db_err)?;
        rows.iter().map(row_to_transfer).collect()
    }

    async fn stats(&self) -> Result<IntelligenceStats, PortError> {
        let row = sqlx::query(
            "SELECT \
               COUNT(*)::BIGINT AS transfers, \
               COUNT(DISTINCT mint)::BIGINT AS mints, \
               COUNT(DISTINCT w)::BIGINT AS wallets \
             FROM transfers, LATERAL (VALUES (source), (destination)) AS p(w)",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(IntelligenceStats {
            transfers: u64::try_from(row.try_get::<i64, _>("transfers").map_err(db_err)?)
                .unwrap_or(0),
            wallets: u64::try_from(row.try_get::<i64, _>("wallets").map_err(db_err)?).unwrap_or(0),
            mints: u64::try_from(row.try_get::<i64, _>("mints").map_err(db_err)?).unwrap_or(0),
            ..IntelligenceStats::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_partitions_by_slot() {
        assert!(SCHEMA_DDL.contains("PARTITION BY RANGE (slot)"));
        assert!(SCHEMA_DDL.contains("transfers_p0"));
    }

    #[test]
    fn db_err_classifies_pool_timeout_as_unavailable() {
        let e = db_err(sqlx::Error::PoolTimedOut);
        assert!(e.is_retryable());
    }
}
