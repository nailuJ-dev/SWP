//! Transactional admission of independently verified, operator-pinned research snapshots.
//! No signature-verification or model-activation claim: the Go importer remains authoritative.
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use std::{collections::HashSet, fs::File, io::Read, path::Path};

pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Document {
    schema: String,
    scope: String,
    #[serde(rename = "PreviousSHA")]
    previous_sha: String,
    reviews: Vec<Value>,
    models: Vec<Value>,
    nodes: Vec<Value>,
    edges: Vec<Value>,
}

pub struct Snapshot {
    document: Document,
    pin: String,
    bytes: Vec<u8>,
}

fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn safe_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a str, &'static str> {
    value[key].as_str().ok_or("invalid review field")
}

impl Snapshot {
    pub fn parse(bytes: Vec<u8>, pin: &str, scope: &str) -> Result<Self, &'static str> {
        if bytes.is_empty()
            || bytes.len() > MAX_BYTES
            || !digest(pin)
            || pin == GENESIS
            || format!("{:x}", Sha256::digest(&bytes)) != pin
        {
            return Err("catalogue size or digest mismatch");
        }
        let document: Document =
            serde_json::from_slice(&bytes).map_err(|_| "invalid catalogue JSON")?;
        if document.schema != "SWP-research-catalog-v1"
            || !safe_id(scope)
            || document.scope != scope
            || !digest(&document.previous_sha)
            || document.reviews.is_empty()
            || document.reviews.len() > 64
            || document.models.len() > 64
            || document.nodes.len() > 512
            || document.edges.len() > 512
            || document
                .models
                .iter()
                .any(|m| m["State"] != "research_only")
        {
            return Err("invalid catalogue scope, capacity or state");
        }
        let mut slots = HashSet::new();
        let mut runs = HashSet::new();
        for r in &document.reviews {
            let policy = field(r, "PolicySHA")?;
            let run = field(r, "RunID")?;
            let sequence = r["Sequence"].as_u64().ok_or("invalid sequence")?;
            if !digest(policy)
                || !safe_id(run)
                || sequence == 0
                || field(r, "Scope")? != scope
                || field(r, "State")? != "champion_retained"
                || !matches!(
                    field(r, "Decision")?,
                    "reject" | "defer" | "request_research"
                )
                || !digest(field(r, "Reviewer")?)
                || !digest(field(r, "FrozenSHA")?)
                || !slots.insert((policy, sequence))
                || !runs.insert((policy, run))
            {
                return Err("invalid or duplicate review binding");
            }
        }
        Ok(Self {
            document,
            pin: pin.to_owned(),
            bytes,
        })
    }

    pub fn from_file(path: &Path, pin: &str, scope: &str) -> Result<Self, &'static str> {
        let meta = path
            .symlink_metadata()
            .map_err(|_| "catalogue unavailable")?;
        if !meta.is_file() || meta.len() > MAX_BYTES as u64 {
            return Err("catalogue must be a bounded regular file");
        }
        let file = File::open(path).map_err(|_| "catalogue unavailable")?;
        if !file
            .metadata()
            .map_err(|_| "catalogue unavailable")?
            .is_file()
        {
            return Err("catalogue must be regular");
        }
        let mut bytes = Vec::new();
        file.take((MAX_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| "catalogue read failed")?;
        Self::parse(bytes, pin, scope)
    }

    fn generation(&self) -> i32 {
        self.document.reviews.len() as i32
    }

    fn extends(&self, parent: Option<&Self>) -> bool {
        match parent {
            None => self.document.previous_sha == GENESIS && self.generation() == 1,
            Some(old) => {
                self.document.scope == old.document.scope
                    && self.document.previous_sha == old.pin
                    && self.generation() == old.generation() + 1
                    && old
                        .document
                        .reviews
                        .iter()
                        .all(|review| self.document.reviews.contains(review))
            }
        }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Admission {
    Advanced,
    AlreadyCurrent,
}

/// External expected head is mandatory. An exact retry is accepted only while
/// that snapshot is still current, with the original predecessor.
pub async fn admit(
    pool: &PgPool,
    snapshot: &Snapshot,
    expected: &str,
) -> Result<Admission, &'static str> {
    if !digest(expected) || expected != snapshot.document.previous_sha {
        return Err("expected head does not match snapshot predecessor");
    }
    let tenant = &snapshot.document.scope;
    let mut tx = pool
        .begin()
        .await
        .map_err(|_| "catalogue transaction failed")?;
    sqlx::query("SET LOCAL lock_timeout = '5s'")
        .execute(&mut *tx)
        .await
        .map_err(|_| "catalogue transaction configuration failed")?;
    sqlx::query("SET LOCAL statement_timeout = '10s'")
        .execute(&mut *tx)
        .await
        .map_err(|_| "catalogue transaction configuration failed")?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('swp-catalogue:' || $1,0))")
        .bind(tenant)
        .execute(&mut *tx)
        .await
        .map_err(|_| "catalogue lock failed")?;
    let head = sqlx::query("SELECT h.sha256,h.generation,s.sealed_bytes FROM research_catalogue_heads h JOIN research_catalogue_snapshots s USING(tenant_id,sha256) WHERE h.tenant_id=$1 FOR UPDATE OF h")
        .bind(tenant)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| "catalogue head read failed")?;
    let parent = match head {
        Some(row) => {
            let pin: String = row.try_get("sha256").map_err(|_| "invalid head digest")?;
            let bytes: Vec<u8> = row
                .try_get("sealed_bytes")
                .map_err(|_| "invalid head bytes")?;
            let generation: i32 = row
                .try_get("generation")
                .map_err(|_| "invalid head generation")?;
            let current = Snapshot::parse(bytes, &pin, tenant)?;
            if generation != current.generation() {
                return Err("catalogue head generation mismatch");
            }
            if pin == snapshot.pin {
                tx.commit().await.map_err(|_| "catalogue commit failed")?;
                return Ok(Admission::AlreadyCurrent);
            }
            if pin != expected {
                return Err("catalogue head conflict");
            }
            Some(current)
        }
        None if expected == GENESIS => None,
        None => return Err("catalogue head conflict"),
    };
    if !snapshot.extends(parent.as_ref()) {
        return Err("catalogue must preserve history and append exactly one review");
    }
    let previous = parent.as_ref().map(|p| p.pin.as_str());
    sqlx::query("INSERT INTO research_catalogue_snapshots(tenant_id,sha256,previous_sha,generation,sealed_bytes) VALUES($1,$2,$3,$4,$5)")
        .bind(tenant)
        .bind(&snapshot.pin)
        .bind(previous)
        .bind(snapshot.generation())
        .bind(&snapshot.bytes)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            if error.as_database_error().is_some_and(|db| {
                db.message() == "catalogue review authorization revoked"
            }) {
                "catalogue review authorization revoked"
            } else {
                "catalogue snapshot insert failed"
            }
        })?;
    if let Some(previous) = previous {
        let updated = sqlx::query("UPDATE research_catalogue_heads SET sha256=$1,generation=$2 WHERE tenant_id=$3 AND sha256=$4")
            .bind(&snapshot.pin)
            .bind(snapshot.generation())
            .bind(tenant)
            .bind(previous)
            .execute(&mut *tx)
            .await
            .map_err(|_| "catalogue head update failed")?;
        if updated.rows_affected() != 1 {
            return Err("catalogue head conflict");
        }
    } else {
        sqlx::query(
            "INSERT INTO research_catalogue_heads(tenant_id,sha256,generation) VALUES($1,$2,$3)",
        )
        .bind(tenant)
        .bind(&snapshot.pin)
        .bind(snapshot.generation())
        .execute(&mut *tx)
        .await
        .map_err(|_| "catalogue genesis failed")?;
    }
    tx.commit().await.map_err(|_| "catalogue commit failed")?;
    Ok(Admission::Advanced)
}

/// Read only an independently pinned current head. Stale or missing pins fail closed.
pub async fn read_head(pool: &PgPool, tenant: &str, pin: &str) -> Result<Snapshot, &'static str> {
    if !safe_id(tenant) || !digest(pin) {
        return Err("invalid catalogue scope or pin");
    }
    let row = sqlx::query("SELECT h.generation,s.sealed_bytes FROM research_catalogue_heads h JOIN research_catalogue_snapshots s USING(tenant_id,sha256) WHERE h.tenant_id=$1 AND h.sha256=$2")
        .bind(tenant)
        .bind(pin)
        .fetch_optional(pool)
        .await
        .map_err(|_| "catalogue head read failed")?
        .ok_or("catalogue head missing or stale")?;
    let bytes: Vec<u8> = row
        .try_get("sealed_bytes")
        .map_err(|_| "invalid head bytes")?;
    let generation: i32 = row
        .try_get("generation")
        .map_err(|_| "invalid head generation")?;
    let snapshot = Snapshot::parse(bytes, pin, tenant)?;
    if generation != snapshot.generation() {
        return Err("catalogue head generation mismatch");
    }
    Ok(snapshot)
}

/// Read the live governance projection for one independently pinned head.
/// A single SQL statement binds the snapshot, registry and revocation view.
pub async fn read_registry(pool: &PgPool, tenant: &str, pin: &str) -> Result<Value, &'static str> {
    if !safe_id(tenant) || !digest(pin) {
        return Err("invalid catalogue scope or pin");
    }
    let row = sqlx::query(
        r#"SELECT h.generation,s.sealed_bytes,
        jsonb_build_object(
            'scope',h.tenant_id,'catalogue_sha256',h.sha256,'generation',h.generation,
            'production_activation_authorized',false,
            'models',coalesce((
                SELECT jsonb_agg(jsonb_build_object(
                    'frozen_sha',m.frozen_sha,'candidate',m.candidate,'state',m.state,
                    'first_catalogue_sha',m.first_catalogue_sha,'first_generation',m.first_generation
                ) ORDER BY m.frozen_sha)
                FROM research_model_versions m
                WHERE m.tenant_id=h.tenant_id AND m.first_generation<=h.generation
            ),'[]'::jsonb),
            'reviews',coalesce((
                SELECT jsonb_agg(jsonb_build_object(
                    'policy_sha',r.policy_sha,'sequence',r.sequence,'run_id',r.run_id,
                    'frozen_sha',r.frozen_sha,'reviewer',r.reviewer,'grade_sha',r.grade_sha,
                    'ledger_head',r.ledger_head,'decision',r.decision,
                    'admitted_catalogue_sha',r.admitted_catalogue_sha,
                    'authorization_revoked',EXISTS(
                        SELECT 1 FROM research_revocations v WHERE v.tenant_id=r.tenant_id
                        AND ((v.kind='reviewer' AND v.digest=r.reviewer)
                             OR (v.kind='policy' AND v.digest=r.policy_sha)))
                ) ORDER BY r.policy_sha,r.sequence)
                FROM research_model_reviews r
                WHERE r.tenant_id=h.tenant_id AND r.admitted_generation<=h.generation
            ),'[]'::jsonb)
        ) AS registry
        FROM research_catalogue_heads h
        JOIN research_catalogue_snapshots s USING(tenant_id,sha256)
        WHERE h.tenant_id=$1 AND h.sha256=$2"#,
    )
    .bind(tenant)
    .bind(pin)
    .fetch_optional(pool)
    .await
    .map_err(|_| "catalogue registry read failed")?
    .ok_or("catalogue head missing or stale")?;
    let bytes: Vec<u8> = row
        .try_get("sealed_bytes")
        .map_err(|_| "invalid head bytes")?;
    let generation: i32 = row
        .try_get("generation")
        .map_err(|_| "invalid head generation")?;
    let registry: Value = row
        .try_get("registry")
        .map_err(|_| "invalid registry projection")?;
    let snapshot = Snapshot::parse(bytes, pin, tenant)?;
    if generation != snapshot.generation() || !registry_matches(&snapshot, &registry) {
        return Err("catalogue registry projection mismatch");
    }
    Ok(registry)
}

fn registry_matches(snapshot: &Snapshot, registry: &Value) -> bool {
    let (Some(models), Some(reviews)) = (
        registry["models"].as_array(),
        registry["reviews"].as_array(),
    ) else {
        return false;
    };
    if models.len() != snapshot.document.models.len()
        || reviews.len() != snapshot.document.reviews.len()
    {
        return false;
    }
    snapshot.document.models.iter().all(|model| {
        models
            .iter()
            .filter(|row| {
                row["frozen_sha"] == model["FrozenSHA"]
                    && row["candidate"] == model["Candidate"]
                    && row["state"] == "research_only"
            })
            .count()
            == 1
    }) && snapshot.document.reviews.iter().all(|review| {
        reviews
            .iter()
            .filter(|row| {
                [
                    ("policy_sha", "PolicySHA"),
                    ("sequence", "Sequence"),
                    ("run_id", "RunID"),
                    ("frozen_sha", "FrozenSHA"),
                    ("reviewer", "Reviewer"),
                    ("grade_sha", "GradeSHA"),
                    ("ledger_head", "Head"),
                    ("decision", "Decision"),
                ]
                .iter()
                .all(|(stored, source)| row[*stored] == review[*source])
                    && row["authorization_revoked"].is_boolean()
            })
            .count()
            == 1
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &[u8] =
        include_bytes!("../../../docs/releases/v0.9.0-dev.6/public-catalog/catalog1.json");
    const SECOND: &[u8] =
        include_bytes!("../../../docs/releases/v0.9.0-dev.6/public-catalog/catalog2.json");

    fn parse(raw: &[u8]) -> Snapshot {
        let pin = format!("{:x}", Sha256::digest(raw));
        Snapshot::parse(raw.to_vec(), &pin, "public-demo").unwrap()
    }

    fn synthetic(value: &Value) -> Result<Snapshot, &'static str> {
        let raw = serde_json::to_vec(value).unwrap();
        let pin = format!("{:x}", Sha256::digest(&raw));
        Snapshot::parse(raw, &pin, "public-demo")
    }

    #[test]
    fn original_public_snapshots_preserve_history() {
        let first = parse(FIRST);
        let second = parse(SECOND);
        assert!(first.extends(None));
        assert!(second.extends(Some(&first)));
        assert!(!second.extends(None));
        assert!(!first.extends(Some(&second)));
        assert!(Snapshot::parse(FIRST.to_vec(), &first.pin, "other-cell").is_err());
        assert!(Snapshot::parse(SECOND.to_vec(), &first.pin, "public-demo").is_err());
    }

    #[test]
    fn refuses_history_rewrite_even_with_new_pin() {
        // Synthetic alterations exercise the storage boundary only.
        // They are not valid signed reviews and cannot pass the Go importer.
        let first = parse(FIRST);
        let mut value: Value = serde_json::from_slice(SECOND).unwrap();
        value["Reviews"][0]["Reason"] = Value::String("rewritten".into());
        let candidate = synthetic(&value).unwrap();
        assert!(!candidate.extends(Some(&first)));
        value["Reviews"][1] = value["Reviews"][0].clone();
        assert!(synthetic(&value).is_err());
    }

    #[test]
    fn registry_projection_must_match_pinned_evidence() {
        let snapshot = parse(FIRST);
        let r = &snapshot.document.reviews[0];
        let m = &snapshot.document.models[0];
        let mut projection = serde_json::json!({
            "models": [{"frozen_sha":m["FrozenSHA"],"candidate":m["Candidate"],"state":"research_only"}],
            "reviews": [{"policy_sha":r["PolicySHA"],"sequence":r["Sequence"],
                "run_id":r["RunID"],"frozen_sha":r["FrozenSHA"],"reviewer":r["Reviewer"],
                "grade_sha":r["GradeSHA"],"ledger_head":r["Head"],"decision":r["Decision"],
                "authorization_revoked":true}]
        });
        assert!(registry_matches(&snapshot, &projection));
        projection["reviews"][0]["decision"] = Value::String("defer".into());
        assert!(!registry_matches(&snapshot, &projection));
    }

    #[test]
    fn refuses_promotional_state_and_unbounded_input() {
        let mut value: Value = serde_json::from_slice(SECOND).unwrap();
        value["Models"][0]["State"] = Value::String("active".into());
        assert!(synthetic(&value).is_err());
        let mut value: Value = serde_json::from_slice(SECOND).unwrap();
        value["Reviews"][0]["Decision"] = Value::String("promote".into());
        assert!(synthetic(&value).is_err());
        assert!(Snapshot::parse(vec![0; MAX_BYTES + 1], GENESIS, "public-demo").is_err());
    }
}
