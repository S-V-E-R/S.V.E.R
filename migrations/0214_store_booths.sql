-- Creator storefronts, phase 1 (docs/STOREFRONTS.md): booths, digital-goods listings, their files
-- and the scan queue. Checkout, orders and entitlements come in a later migration.
CREATE TABLE booths (
    owner_id text PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    status text NOT NULL DEFAULT 'OPEN' CHECK (status IN ('OPEN', 'CLOSED')),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE store_products (
    id text PRIMARY KEY,
    owner_id text NOT NULL REFERENCES booths(owner_id) ON DELETE CASCADE,
    kind text NOT NULL DEFAULT 'DIGITAL' CHECK (kind IN ('DIGITAL')),
    -- Set at creation and never changed, so item links keep working.
    slug text NOT NULL CHECK (slug ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND length(slug) <= 60),
    title text NOT NULL,
    description text NOT NULL DEFAULT '',
    -- With pay what you want, the price is the minimum. $3 is the site-wide minimum (Joe).
    price_cents integer NOT NULL CHECK (price_cents BETWEEN 300 AND 100000),
    pwyw boolean NOT NULL DEFAULT false,
    license text NOT NULL CHECK (license IN ('PERSONAL', 'ON_STREAM', 'COMMERCIAL')),
    compatibility text[] NOT NULL DEFAULT '{}',
    download_limit integer CHECK (download_limit BETWEEN 1 AND 100),
    -- Public preview images (setup-photo sizes: {key}/400.webp and {key}/1600.webp).
    image_keys text[] NOT NULL DEFAULT '{}',
    status text NOT NULL DEFAULT 'DRAFT' CHECK (status IN ('DRAFT', 'LISTED', 'UNLISTED')),
    -- Staff removal after a report; the owner can't list it again.
    removed_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (owner_id, slug)
);
CREATE INDEX store_products_listed ON store_products (owner_id, created_at DESC)
    WHERE status = 'LISTED' AND removed_at IS NULL;

CREATE TABLE digital_assets (
    id text PRIMARY KEY,
    product_id text NOT NULL REFERENCES store_products(id) ON DELETE CASCADE,
    version integer NOT NULL CHECK (version > 0),
    filename text NOT NULL,
    storage_key text NOT NULL UNIQUE,
    bytes bigint,
    sha256 text,
    scan_status text NOT NULL DEFAULT 'UPLOADING'
        CHECK (scan_status IN ('UPLOADING', 'SCANNING', 'CLEAN', 'REJECTED')),
    scan_note text,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (product_id, version)
);
-- Exact copies of another booth's files are refused.
CREATE INDEX digital_assets_sha256 ON digital_assets (sha256) WHERE sha256 IS NOT NULL;

CREATE TABLE store_scan_jobs (
    asset_id text PRIMARY KEY REFERENCES digital_assets(id) ON DELETE CASCADE,
    available_at timestamptz NOT NULL DEFAULT now(),
    lease_until timestamptz,
    lease_token text,
    attempts integer NOT NULL DEFAULT 0
);

-- Private store objects waiting to be deleted (staged uploads, deleted listings, erased
-- accounts). The API's store loop deletes them, skipping any key a live file still uses.
CREATE TABLE store_file_deletions (
    storage_key text PRIMARY KEY,
    created_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE reports DROP CONSTRAINT IF EXISTS reports_target_type_check;
ALTER TABLE reports ADD CONSTRAINT reports_target_type_check CHECK (target_type IN ('profile','wall_post','wall_reply','fan_art','setup_photo','chat_message','live_stream','emote','faction_post','guild','guild_emblem','vod','highlight','clip','beacon','dm_message','beacon_comment','wall_tile','light','outside_message','store_product'));

-- Store checkouts stay off until Stripe Tax is set up (Joe, December 5, 2026).
INSERT INTO feature_switches(name, off) VALUES ('store_sales', true) ON CONFLICT (name) DO NOTHING;
