//! Host-neutral registry of the launchers that fill Neos seats.
//!
//! A host is any launcher runtime (for example an agent product) that spawns
//! workers speaking the shared `dot.report` / `dot.ask-questions` protocol.
//! The service knows hosts only as owner-registered data: a name, a band of
//! internal slot numbers and whether its seats may join the model API pool.
//! Everything host-specific (how workers are spawned, how their IDs look, how
//! the private proof is delivered) lives in the host contracts of the Build
//! Neos skill, never in this code.
use rusqlite::{params, Connection, OptionalExtension};

/// Highest public seat number per host (`name.1` ..= `name.40`).
pub const MAX_SLOTS: i64 = 40;
/// Pool size used until the owner records a target.
pub const DEFAULT_TARGET: i64 = 5;
/// Internal slot = band * BAND + public number. Band 0 keeps the numeric
/// slots of seats saved before hosts were named.
const BAND: i64 = 1000;
const MAX_BANDS: i64 = 64;

#[derive(Debug, Clone, PartialEq)]
pub struct Host {
    pub domain: String,
    pub band: i64,
    pub model_api: bool,
}

impl Host {
    pub fn slot(&self, n: i64) -> i64 {
        self.band * BAND + n
    }
    pub fn number(&self, slot: i64) -> i64 {
        slot - self.band * BAND
    }
    pub fn alias(&self, n: i64) -> String {
        format!("{}.{n}", self.domain)
    }
}

/// Host names are lowercase ASCII words; they are labels, not credentials.
pub fn valid_name(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=24).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// Shared rule for runtime worker IDs. A host contract may say more about
/// their shape; the launcher checks that before binding.
pub fn valid_worker(id: &str) -> bool {
    (1..=240).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/_.:-".contains(&c))
}

/// Split `name.N` without consulting the registry.
pub fn split_alias(s: &str) -> Option<(&str, i64)> {
    let (domain, number) = s.split_once('.')?;
    let n = number.parse::<i64>().ok()?;
    (valid_name(domain) && (1..=MAX_SLOTS).contains(&n) && number == n.to_string())
        .then_some((domain, n))
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Host> {
    Ok(Host {
        domain: r.get(0)?,
        band: r.get(1)?,
        model_api: r.get::<_, i64>(2)? != 0,
    })
}

pub fn get(db: &Connection, domain: &str) -> rusqlite::Result<Option<Host>> {
    if !ready(db)? {
        return Ok(None);
    }
    db.query_row(
        "SELECT domain,band,model_api FROM neos_hosts WHERE domain=?1",
        [domain],
        row,
    )
    .optional()
}

pub fn all(db: &Connection) -> rusqlite::Result<Vec<Host>> {
    if !ready(db)? {
        return Ok(Vec::new());
    }
    let mut q = db.prepare("SELECT domain,band,model_api FROM neos_hosts ORDER BY band")?;
    let rows = q.query_map([], row)?.collect();
    rows
}

/// Stores opened without the roster (offline tools, older fixtures) have no
/// registry yet; they simply know no hosts.
fn ready(db: &Connection) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='neos_hosts')",
        [],
        |r| r.get(0),
    )
}

/// Host owning an internal slot number, if that band is registered.
pub fn for_slot(db: &Connection, slot: i64) -> rusqlite::Result<Option<Host>> {
    if !(1..=MAX_SLOTS).contains(&(slot.rem_euclid(BAND))) || !ready(db)? {
        return Ok(None);
    }
    db.query_row(
        "SELECT domain,band,model_api FROM neos_hosts WHERE band=?1",
        [slot.div_euclid(BAND)],
        row,
    )
    .optional()
}

/// Resolve `name.N` to its registered host and internal slot.
pub fn resolve(db: &Connection, s: &str) -> rusqlite::Result<Option<(Host, i64)>> {
    let Some((domain, n)) = split_alias(s) else {
        return Ok(None);
    };
    Ok(get(db, domain)?.map(|h| {
        let slot = h.slot(n);
        (h, slot)
    }))
}

/// SQL expression naming the host of `column` (an internal slot number).
pub fn sql_domain_of(column: &str) -> String {
    format!("(SELECT domain FROM neos_hosts WHERE band={column}/{BAND})")
}

/// True when seats exist that were saved before hosts were named and band 0
/// is not yet owned by a host.
pub fn unowned_legacy(db: &Connection) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM neos_hosts WHERE band=0) AND EXISTS(SELECT 1 FROM seats
           WHERE source='dot-worker' AND slot BETWEEN 1 AND ?1 AND json_extract(payload,'$.seatAlias') IS NULL)",
        [MAX_SLOTS],
        |r| r.get(0),
    )
}

/// Register a host, or return the existing one. A new host takes the lowest
/// free band, except that band 0 is kept for legacy seats until a host adopts
/// them explicitly; the adopting host inherits their model API access.
pub fn register(
    db: &Connection,
    domain: &str,
    adopt_legacy: bool,
) -> rusqlite::Result<Option<Host>> {
    if !valid_name(domain) {
        return Ok(None);
    }
    if let Some(h) = get(db, domain)? {
        return Ok((!adopt_legacy || h.band == 0).then_some(h));
    }
    let legacy = unowned_legacy(db)?;
    if adopt_legacy && !legacy {
        return Ok(None);
    }
    let band: Option<i64> = if adopt_legacy {
        Some(0)
    } else {
        db.query_row(
            "WITH RECURSIVE b(n) AS (SELECT ?1 UNION ALL SELECT n+1 FROM b WHERE n+1<?2)
             SELECT n FROM b WHERE n NOT IN (SELECT band FROM neos_hosts) ORDER BY n LIMIT 1",
            params![i64::from(legacy), MAX_BANDS],
            |r| r.get(0),
        )
        .optional()?
    };
    let Some(band) = band else { return Ok(None) };
    db.execute(
        "INSERT INTO neos_hosts VALUES(?1,?2,?3)",
        params![domain, band, i64::from(adopt_legacy)],
    )?;
    get(db, domain)
}

pub fn set_model_api(db: &Connection, domain: &str, on: bool) -> rusqlite::Result<bool> {
    Ok(db.execute(
        "UPDATE neos_hosts SET model_api=?2 WHERE domain=?1",
        params![domain, i64::from(on)],
    )? == 1)
}

/// Create the registry and adopt hosts already named in saved bindings,
/// targets and seats, in the bands those records already use.
pub fn setup(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS neos_hosts(
           domain TEXT PRIMARY KEY, band INTEGER NOT NULL UNIQUE CHECK(band BETWEEN 0 AND 63),
           model_api INTEGER NOT NULL DEFAULT 0 CHECK(model_api IN (0,1))
         ) STRICT;",
    )?;
    let mut known: Vec<(String, i64)> = Vec::new();
    {
        let mut q = db.prepare(
            "SELECT domain, slot/1000 FROM provider_bindings
             UNION SELECT substr(a,1,instr(a,'.')-1), slot/1000 FROM
               (SELECT json_extract(payload,'$.seatAlias') a, slot FROM seats WHERE a IS NOT NULL)",
        )?;
        for r in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            known.push(r?);
        }
    }
    for (domain, band) in known {
        if !valid_name(&domain) || !(0..MAX_BANDS).contains(&band) {
            continue;
        }
        // A host that already owns band 0 also owns the unnamed seats there,
        // which were free to use the model API before hosts existed.
        let api = band == 0;
        db.execute(
            "INSERT INTO neos_hosts VALUES(?1,?2,?3) ON CONFLICT DO NOTHING",
            params![domain, band, i64::from(api)],
        )?;
    }
    // A target alone does not say which host owns unnamed legacy seats; leave
    // that to an explicit adoption rather than guessing.
    if unowned_legacy(db)? {
        return Ok(());
    }
    let mut q = db.prepare("SELECT domain FROM provider_targets ORDER BY domain")?;
    let targets: Vec<String> = q
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for domain in targets {
        register(db, &domain, false)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE seats(seat_id TEXT, source TEXT, slot INTEGER, payload TEXT);
             CREATE TABLE provider_bindings(domain TEXT, slot INTEGER);
             CREATE TABLE provider_targets(domain TEXT PRIMARY KEY, target INTEGER);",
        )
        .unwrap();
        db
    }

    #[test]
    fn names_and_aliases_are_generic() {
        assert_eq!(split_alias("any-host.3"), Some(("any-host", 3)));
        for bad in ["x.0", "x.41", "x.01", "X.1", "1x.1", "x", "x.y", ""] {
            assert!(split_alias(bad).is_none(), "{bad}");
        }
        assert!(valid_worker("/root/agent_1") && valid_worker("session_01ABC"));
        assert!(!valid_worker("has space") && !valid_worker(""));
    }

    #[test]
    fn fresh_install_assigns_bands_in_order_and_resolves_slots() {
        let db = db();
        setup(&db).unwrap();
        let a = register(&db, "alpha", false).unwrap().unwrap();
        let b = register(&db, "beta", false).unwrap().unwrap();
        assert_eq!((a.band, b.band, a.model_api), (0, 1, false));
        assert_eq!(register(&db, "alpha", false).unwrap(), Some(a.clone()));
        assert_eq!(
            resolve(&db, "beta.2").unwrap().map(|(h, s)| (h.domain, s)),
            Some(("beta".into(), 1002))
        );
        assert!(resolve(&db, "gamma.1").unwrap().is_none());
        assert_eq!(
            for_slot(&db, 1002).unwrap().map(|h| h.domain),
            Some("beta".into())
        );
        assert!(for_slot(&db, 1041).unwrap().is_none() && for_slot(&db, 2001).unwrap().is_none());
        let got: String = db
            .query_row(&format!("SELECT {}", sql_domain_of("?1")), [1040], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(got, "beta");
        assert!(set_model_api(&db, "beta", true).unwrap());
        assert!(get(&db, "beta").unwrap().unwrap().model_api);
    }

    #[test]
    fn legacy_seats_stay_in_band_zero_until_adopted() {
        let db = db();
        db.execute("INSERT INTO seats VALUES('s','dot-worker',3,'{}')", [])
            .unwrap();
        setup(&db).unwrap();
        // A new host never silently takes over the unnamed legacy seats.
        assert_eq!(register(&db, "newhost", false).unwrap().unwrap().band, 1);
        assert!(register(&db, "newhost", true).unwrap().is_none());
        let legacy = register(&db, "old", true).unwrap().unwrap();
        assert_eq!((legacy.band, legacy.model_api), (0, true));
        assert_eq!(
            for_slot(&db, 3).unwrap().map(|h| h.domain),
            Some("old".into())
        );
        assert!(register(&db, "other", true).unwrap().is_none());
    }

    #[test]
    fn setup_adopts_hosts_already_named_in_saved_records() {
        let db = db();
        db.execute_batch(
            "INSERT INTO seats VALUES('a','dot-worker',3,'{}');
             INSERT INTO seats VALUES('b','dot-worker',1002,'{\"seatAlias\":\"second.2\"}');
             INSERT INTO provider_bindings VALUES('first',4);
             INSERT INTO provider_targets VALUES('third',3);",
        )
        .unwrap();
        setup(&db).unwrap();
        setup(&db).unwrap();
        let hosts: Vec<_> = all(&db)
            .unwrap()
            .into_iter()
            .map(|h| (h.domain, h.band, h.model_api))
            .collect();
        assert_eq!(
            hosts,
            vec![
                ("first".into(), 0, true),
                ("second".into(), 1, false),
                ("third".into(), 2, false)
            ]
        );
    }
}
