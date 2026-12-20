//! Opt in with `cargo test --release --no-default-features --test knowledge_latency -- --ignored --nocapture`.
//! Populate the real schema in one transaction, then time the same public
//! command path the desktop UI uses. Excludes WebView IPC, layout and paint.
use anyhow::Result;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{path::Path, time::Instant};
use tauris::Store;

fn seed(dir: &Path) -> Result<()> {
    drop(Store::open(dir)?);
    let db = Connection::open(dir.join("tauris.db"))?;
    db.execute_batch(r#"
        PRAGMA foreign_keys=ON;
        BEGIN;
        CREATE TEMP TABLE fixture(i INTEGER PRIMARY KEY,kind TEXT,id TEXT,p TEXT,title TEXT);
        WITH RECURSIVE numbers(i) AS (
            VALUES(0) UNION ALL SELECT i+1 FROM numbers WHERE i<9999
        )
        INSERT INTO fixture SELECT i,
            CASE WHEN i%10=0 THEN 'source' WHEN i%10<5 THEN 'note'
                 WHEN i%10<8 THEN 'document' ELSE 'sheet' END,
            'item-'||i, 'project-'||(i/500), 'Reef survey '||i FROM numbers;
        INSERT INTO projects SELECT DISTINCT p,p,'#167768' FROM fixture;
        INSERT INTO documents(id,revision,updated_at,word_count,title,project_id)
            SELECT id,1,'2025-01-01T00:00:00Z',2,title,p FROM fixture WHERE kind='document';
        INSERT INTO document_blocks(version,document_id,block_id,body,plain,word_count)
            SELECT i,id,'intro','{"type":"paragraph","attrs":{"id":"intro"},"content":[{"type":"text","text":"Depth measurements"}]}',
                'Depth measurements',2 FROM fixture WHERE kind='document';
        INSERT INTO document_revisions(document_id,revision,updated_at,actor,word_count,block_keys)
            SELECT id,1,'2025-01-01T00:00:00Z','user',2,json_array(i) FROM fixture WHERE kind='document';
        INSERT INTO draft_fts(rowid,plain) SELECT version,plain FROM document_blocks;
        INSERT INTO research_notes(seq,id,revision,evidence_id,updated_at,project_id)
            SELECT i,id,1,'e-'||i,'2025-01-02T00:00:00Z',p FROM fixture WHERE kind='note';
        INSERT INTO evidence_revisions(id,note_id,snapshot)
            SELECT 'e-'||i,id,json_object('title',title,'revision',1,'id',id,'evidence_id','e-'||i,
                'body','Water temperature observations') FROM fixture WHERE kind='note';
        INSERT INTO research_fts(rowid,title,details)
            SELECT i,title,'Water temperature observations' FROM fixture WHERE kind='note';
        INSERT INTO sheets(id,title,revision,updated_at,cells,widths)
            SELECT id,title,1,'2025-01-03T00:00:00Z','{}','{}' FROM fixture WHERE kind='sheet';
        INSERT INTO sources(id,title,name,format,size,url,status,updated_at)
            SELECT id,title,title,'url',0,'https://example.org/'||id,'ready','2025-01-04T00:00:00Z'
            FROM fixture WHERE kind='source';
        INSERT INTO project_items(project_id,kind,item_id)
            SELECT p,kind,id FROM fixture WHERE kind IN ('source','sheet');
        WITH hops(n) AS (VALUES(1),(3),(7),(13),(31))
        INSERT INTO item_links(from_kind,from_id,to_kind,to_id,label,locator)
            SELECT a.kind,a.id,b.kind,b.id,'References',''
            FROM fixture a CROSS JOIN hops JOIN fixture b ON b.i=(a.i/500)*500+(a.i+n)%500;
        WITH RECURSIVE pages(page) AS (
            VALUES(1) UNION ALL SELECT page+1 FROM pages WHERE page<100
        )
        INSERT INTO source_pages(id,page,locator,text)
            SELECT id,page,'p. '||page,'Reef observations at station'||(page+100)||
                ' for tide'||(page%10)||'. The coastal transect records depth, wind and sunlight for '||
                title||'.' FROM fixture CROSS JOIN pages WHERE kind='source';
        COMMIT;
    "#)?;
    for (name, expected) in [
        ("project_items", 10_000),
        ("item_links", 50_000),
        ("source_pages", 100_000),
    ] {
        let actual: i64 =
            db.query_row(&format!("SELECT count(*) FROM {name}"), [], |r| r.get(0))?;
        assert_eq!(actual, expected, "{name}");
    }
    Ok(())
}

fn sample(label: &str, budget: f64, mut run: impl FnMut(usize) -> Result<()>) -> Result<bool> {
    let mut ms = [0.0; 40];
    for (i, elapsed) in ms.iter_mut().enumerate() {
        let start = Instant::now();
        run(i)?;
        *elapsed = start.elapsed().as_secs_f64() * 1000.;
    }
    ms.sort_by(f64::total_cmp);
    println!(
        "{label:26} p50 {:7.2} ms, p95 {:7.2} ms (target < {budget} ms)",
        ms[19], ms[37]
    );
    Ok(ms[37] < budget)
}

#[test]
#[ignore = "full knowledge workspace latency benchmark"]
fn knowledge_latency() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let start = Instant::now();
    seed(dir.path())?;
    println!(
        "Seeded 10,000 items, 50,000 links and 100,000 passages in {:.2}s",
        start.elapsed().as_secs_f64()
    );
    let store = Store::open(dir.path())?;
    let call = |name: &str, args: Value| store.call(name, args, "user");
    let project = |i: usize| format!("project-{}", i % 20);
    let mut ok = sample("Document metadata", 100., |i| {
        let id = format!("item-{}", i * 230 + 5);
        assert_eq!(call("get_document", json!({"document_id":id}))?["id"], id);
        Ok(())
    })?;
    ok &= sample("Project list (100)", 100., |i| {
        let result = call("list_items", json!({"project_id":project(i),"limit":100}))?;
        assert_eq!(result.as_array().unwrap().len(), 100);
        Ok(())
    })?;
    ok &= sample("Project (500 / 2,500)", 100., |i| {
        let result = call("read_project", json!({"project_id":project(i)}))?;
        assert_eq!(result["items"].as_array().unwrap().len(), 500);
        assert_eq!(result["links"].as_array().unwrap().len(), 2500);
        Ok(())
    })?;
    ok &= sample("Incoming + outgoing links", 100., |i| {
        let id = format!("item-{}", i * 230 + 5);
        let result = call("get_connections", json!({"kind":"document","id":id}))?;
        assert_eq!(result["links"].as_array().unwrap().len(), 10);
        Ok(())
    })?;
    ok &= sample("Project notes (100)", 100., |i| {
        let result = call("list_notes", json!({"project_id":project(i)}))?;
        assert_eq!(result.as_array().unwrap().len(), 100);
        Ok(())
    })?;
    ok &= sample("Find a workspace item", 150., |i| {
        let id = i * 240 + 500;
        let result = call("list_items", json!({"query":format!("survey {id}")}))?;
        assert!(result[0]["title"].is_string());
        Ok(())
    })?;
    ok &= sample("Source text (1k matches)", 150., |i| {
        let result = call(
            "search_sources",
            json!({"query":format!("station{}",101+i),"limit":20}),
        )?;
        assert_eq!(result.as_array().unwrap().len(), 20);
        Ok(())
    })?;
    ok &= sample("Project source text (10k)", 150., |i| {
        let result = call(
            "search_sources",
            json!({"project_id":project(i),"query":format!("tide{}",i%10),"limit":20}),
        )?;
        assert_eq!(result.as_array().unwrap().len(), 20);
        Ok(())
    })?;
    assert!(ok, "One or more knowledge p95 targets were missed");
    Ok(())
}
