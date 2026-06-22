-- WalletLens initial schema.
--
-- The `transfers` table is range-partitioned by `slot` (horizontal data
-- partitioning / sharding-ready): old slot ranges can be detached and archived
-- independently, and writes spread across partitions. `amount` is stored as
-- TEXT to represent u128 base units without a NUMERIC/decimal dependency.
--
-- This mirrors `SCHEMA_DDL` in `crates/walletlens-infra/src/pg.rs`, which the
-- `PgTransferStore` (feature `postgres`) applies at startup. It is also mounted
-- into the Postgres container's init directory by docker-compose.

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

-- Seed partition covering the first million slots. Additional partitions are
-- created as the chain advances (e.g. transfers_p1 FROM (1000000) TO (2000000)).
CREATE TABLE IF NOT EXISTS transfers_p0 PARTITION OF transfers
    FOR VALUES FROM (0) TO (1000000);

-- Secondary indexes powering the wallet/mint lookup queries.
CREATE INDEX IF NOT EXISTS transfers_source_idx ON transfers (source);
CREATE INDEX IF NOT EXISTS transfers_destination_idx ON transfers (destination);
CREATE INDEX IF NOT EXISTS transfers_mint_idx ON transfers (mint);
