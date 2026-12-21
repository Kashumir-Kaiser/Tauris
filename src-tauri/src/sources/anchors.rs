//! Evidence coordinates use the same UTF-16 units as DOM Range and the draft
//! editor. Always resolve against the original page, never a nearby match.
use super::*;
use crate::writing::byte_at;

pub(super) fn paragraphs(body: &str) -> Vec<Value> {
    let mut ranges = Vec::new();
    let mut offset = 0;
    // Cap metadata amplification on pathologically fragmented lines.
    for line in body.split_inclusive('\n').take(4096) {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            let start = offset
                + line[..line.len() - line.trim_start().len()]
                    .encode_utf16()
                    .count();
            let end = start + trimmed.encode_utf16().count();
            ranges.push(json!({"number":ranges.len()+1,"start":start,"end":end}));
        }
        offset += line.encode_utf16().count();
    }
    ranges
}

fn bounds(text: &str, a: &Value) -> Result<Option<(usize, usize)>> {
    if a["start"].is_null() && a["end"].is_null() {
        return Ok(None);
    }
    let start = byte_at(
        text,
        a["start"].as_i64().context("Missing selection start")?,
    )?;
    let end = byte_at(text, a["end"].as_i64().context("Missing selection end")?)?;
    ensure!(start < end, "Select a nonempty source passage");
    Ok(Some((start, end)))
}
fn paragraph<'a>(passage: &'a Value, a: &Value) -> Result<Option<&'a Value>> {
    if a["paragraph"].is_null() {
        return Ok(None);
    }
    let n = a["paragraph"]
        .as_u64()
        .filter(|n| (1..=262144).contains(n))
        .context("Paragraph numbers start at 1")?;
    let p = &passage["paragraphs"][n as usize - 1];
    ensure!(p.is_object(), "Paragraph not found");
    Ok(Some(p))
}
fn anchor(p: &Value, span: Option<(usize, usize)>) -> Value {
    let mut a = json!({"page":p["page"],"status":"exact"});
    for field in ["start_ms", "end_ms", "speaker"] {
        if !p[field].is_null() {
            a[field] = p[field].clone()
        }
    }
    if let Some((l, r)) = span {
        let s = p["text"].as_str().unwrap_or_default();
        let start = s[..l].encode_utf16().count();
        let end = start + s[l..r].encode_utf16().count();
        a["start"] = json!(start);
        a["end"] = json!(end);
        if let Some(row) = p["paragraphs"].as_array().and_then(|rows| {
            rows.iter()
                .find(|row| row["end"].as_u64().unwrap_or(0) > start as u64)
        }) {
            a["paragraph"] = row["number"].clone()
        }
    }
    a
}

pub(crate) fn passage(db: &Connection, args: &Value) -> Result<Value> {
    let id = text(args, "id")?;
    let n = if args.get("page").is_none() && args.get("start_ms").is_some() {
        let at = number(args, "start_ms", 0, i64::MAX as u64)?;
        db.query_row("SELECT page FROM source_cues WHERE id=? AND start_ms<=? AND (end_ms IS NULL OR end_ms>?) ORDER BY start_ms DESC,page LIMIT 1",params![id,at,at],|r|r.get::<_,u64>(0)).context("No cue covers that time")?
    } else {
        page(args)?
    };
    let data = read(db, &json!({"id":id,"page":n}))?;
    let mut p = data["pages"][0].clone();
    let body = p["text"]
        .as_str()
        .context("No indexed passage at that location")?;
    let range = bounds(body, args)?;
    let para = paragraph(&p, args)?
        .map(|value| bounds(body, value))
        .transpose()?
        .flatten();
    if let (Some((l, r)), Some((a, b))) = (range, para) {
        ensure!(l >= a && r <= b, "Selection is outside that paragraph")
    }
    if let Some(at) = args["start_ms"].as_u64() {
        ensure!(
            p["start_ms"].as_u64().is_some_and(|t| t <= at)
                && p["end_ms"].as_u64().is_none_or(|t| t > at),
            "The requested time falls outside this cue"
        );
    }
    let selected = range.or(para);
    let a = anchor(&p, selected);
    let quote = if let Some((l, r)) = selected {
        body[l..r].to_owned()
    } else {
        body.to_owned()
    };
    // Scoped reads must not expose unselected text or nearby evidence.
    if selected.is_some() {
        p["text"] = json!(quote);
        p.as_object_mut().unwrap().remove("paragraphs");
    }
    p["source_anchor"] = a;
    p["id"] = json!(id);
    p["title"] = data["title"].clone();
    p["quote"] = json!(quote);
    Ok(p)
}

fn evidence_range(s: &str, requested: &Value, quote: &str) -> Result<Option<(usize, usize)>> {
    if let Some((l, r)) = bounds(s, requested)? {
        ensure!(
            !quote.is_empty() && &s[l..r] == quote,
            "Quote must match the selected text exactly"
        );
        return Ok(Some((l, r)));
    }
    if quote.is_empty() {
        return Ok(None);
    }
    let l = s
        .find(quote)
        .context("Quote must match the source page exactly")?;
    ensure!(
        s.rfind(quote) == Some(l),
        "This excerpt occurs more than once. Select the exact text or provide UTF-16 offsets."
    );
    Ok(Some((l, l + quote.len())))
}

pub(crate) fn save(db: &Connection, args: &Value, note: &mut Value) -> Result<()> {
    let requested = &args["source_anchor"];
    scrub(note);
    ensure!(
        requested.is_null() || requested.is_object(),
        "Invalid source anchor"
    );
    for key in ["source_id", "source_page"] {
        if let Some(v) = args.get(key) {
            note[key] = v.clone()
        }
    }
    if !requested.is_null() {
        ensure!(
            requested["page"].as_u64().is_some(),
            "An anchor requires a page number"
        );
        ensure!(
            args["source_page"].is_null() || args["source_page"] == requested["page"],
            "Conflicting source page and anchor"
        );
        note["source_page"] = requested["page"].clone();
    }
    if note["source_page"].is_null() {
        if !note["source_id"].is_null() {
            text(note, "source_id")?;
        }
        note.as_object_mut().unwrap().remove("source_anchor");
        return Ok(());
    }
    let id = text(note, "source_id")?;
    let page = note["source_page"]
        .as_u64()
        .context("Choose a source page starting at 1")?;
    let data = read(db, &json!({"id":id,"page":page}))?;
    let p = &data["pages"][0];
    let s = p["text"]
        .as_str()
        .context("Open and index this source page before citing it")?;
    let quote = note["quote"].as_str().unwrap_or_default();
    // Editing a personal annotation may omit unchanged coordinates. Validate
    // them again against the current text before creating a new revision.
    let old = &note["source_anchor"];
    let previous = bounds(s, old)
        .ok()
        .flatten()
        .filter(|&(l, r)| &s[l..r] == quote);
    let span = if requested.is_null() && previous.is_some() && old["page"] == page {
        previous
    } else {
        evidence_range(s, requested, quote)?
    };
    let mut a = anchor(p, span);
    if let Some(para) = paragraph(p, requested)? {
        ensure!(
            span.is_none() || para["number"] == a["paragraph"],
            "Selected paragraph does not match the quote"
        );
        a["paragraph"] = para["number"].clone();
    }
    for key in ["start_ms", "end_ms", "speaker"] {
        ensure!(
            requested[key].is_null() || requested[key] == a[key],
            "The cue metadata no longer matches"
        );
    }
    if let Some((l, r)) = span {
        let mut proof = json!({});
        proof["prefix"] = json!(s[..l]
            .chars()
            .rev()
            .take(40)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<String>());
        proof["suffix"] = json!(s[r..].chars().take(40).collect::<String>());
        proof["repeated"] = json!(s.find(quote) != s.rfind(quote));
        proof["page_hash"] = json!(format!("{:x}", Sha256::digest(s.as_bytes())));
        note["_source_context"] = proof;
    }
    note["source_anchor"] = a;
    if note["locator"].as_str().is_none_or(|s| s.trim().is_empty()) {
        note["locator"] = p["locator"].clone()
    }
    Ok(())
}

// Matching context stays inside evidence revisions, never in the app/MCP reply.
pub(crate) fn scrub(note: &mut Value) -> Value {
    note.as_object_mut()
        .and_then(|n| n.remove("_source_context"))
        .unwrap_or(Value::Null)
}

// Return a live location alongside immutable evidence. Hash identity keeps
// repeated quotations unambiguous until OCR or re-indexing changes a page.
pub(crate) fn resolve(db: &Connection, note: &mut Value) -> Result<()> {
    let proof = scrub(note);
    let (Some(id), Some(page), Some(q)) = (
        note["source_id"].as_str(),
        note["source_page"].as_u64(),
        note["quote"].as_str().filter(|s| !s.is_empty()),
    ) else {
        return Ok(());
    };
    let old = &note["source_anchor"];
    // Notebook lists can contain many quotations from one large book. Read
    // only the indexed row, and build paragraph metadata only after a change.
    let mut stmt = db.prepare_cached(
        "SELECT p.text,c.start_ms,c.end_ms,c.speaker
        FROM source_pages p LEFT JOIN source_cues c ON c.id=p.id AND c.page=p.page
        WHERE p.id=? AND p.page=?",
    )?;
    let mut rows = stmt.query(params![id, page])?;
    let mut p = json!({"page":page});
    let body = if let Some(row) = rows.next()? {
        cue_fields(row, 1, &mut p)?;
        row.get_ref(0)?.as_str()?
    } else {
        ""
    };
    let first = body.find(q);
    let mut status = "missing";
    let mut updated = old.clone();
    if updated.is_null() {
        updated = json!({"page":page})
    }
    if let Some(l) = first {
        if proof["page_hash"] == format!("{:x}", Sha256::digest(body.as_bytes()))
            && old["start_ms"] == p["start_ms"]
            && old["end_ms"] == p["end_ms"]
            && old["speaker"] == p["speaker"]
        {
            return Ok(());
        }
        let pos = if proof["repeated"] != true && first == body.rfind(q) {
            Some(l)
        } else {
            let before = proof["prefix"].as_str().unwrap_or("");
            let after = proof["suffix"].as_str().unwrap_or("");
            let context = format!("{before}{q}{after}");
            body.find(&context)
                .filter(|&n| body.rfind(&context) == Some(n))
                .map(|n| n + before.len())
        };
        if let Some(l) = pos {
            p["text"] = json!(body);
            p["paragraphs"] = Value::Array(paragraphs(body));
            updated = anchor(&p, Some((l, l + q.len())));
            status = if old["start"] == updated["start"]
                && old["start_ms"] == updated["start_ms"]
                && old["end_ms"] == updated["end_ms"]
                && old["speaker"] == updated["speaker"]
            {
                "exact"
            } else {
                "moved"
            };
        } else {
            status = "ambiguous";
        }
    }
    if matches!(status, "missing" | "ambiguous") {
        updated = json!({"page":page})
    }
    updated["status"] = json!(status);
    note["original_source_anchor"] = old.clone();
    note["source_anchor"] = updated;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_use_utf16_and_reject_surrogates_and_ambiguous_quotes() -> Result<()> {
        let s = "🙂 Rate\n\n  Rate";
        let rows = paragraphs(s);
        assert_eq!(
            rows,
            vec![
                json!({"number":1,"start":0,"end":7}),
                json!({"number":2,"start":11,"end":15})
            ]
        );
        assert!(evidence_range(s, &Value::Null, "Rate").is_err());
        assert!(bounds(s, &json!({"start":1,"end":2})).is_err());
        assert!(bounds(s, &json!({"start":0,"end":35})).is_err());
        assert!(evidence_range(s, &rows[1], "rate").is_err());
        let (l, r) = evidence_range(s, &rows[1], "Rate")?.unwrap();
        assert_eq!(&s[l..r], "Rate");
        Ok(())
    }

    #[test]
    fn edited_cues_keep_the_original_evidence_and_reject_forged_timing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = crate::Store::open(dir.path())?;
        let ui = |name: &str, args| store.call(name, args, "user");
        let upload = ui(
            "begin_source_upload",
            json!({"size":4,"name":"caption.SRT"}),
        )?;
        let id = &upload["upload_id"];
        ui(
            "append_source_chunk",
            json!({"upload_id":id,"offset":0,"data":STANDARD.encode("text")}),
        )?;
        let source = ui(
            "finish_source_upload",
            json!({"upload_id":id,"project_id":"personal"}),
        )?;
        assert_eq!(source["format"], "srt");
        let source = &source["id"];
        let cue = |words: &str, start: u32, end: u32| {
            ui(
                "index_source",
                json!({"id":source,"done":true,"pages":[{
                    "page":1,"locator":"00:00:01.000","start_ms":start,"end_ms":end,"speaker":"Director","text":words
                }]}),
            )
        };
        assert!(cue("Revenue", 2000, 1000).is_err());
        cue("Revenue increased", 1000, 2300)?;
        let mut input = json!({"project_id":"personal","source_id":source,"title":"Sales","quote":"Revenue",
            "source_anchor":{"page":1,"start":0,"end":7,"start_ms":1001}});
        assert!(ui("save_research_note", input.clone()).is_err());
        input["source_anchor"]["start_ms"] = json!(1000);
        let saved = ui("save_research_note", input)?;
        assert!(saved.get("_source_context").is_none());
        assert_eq!(saved["source_anchor"]["speaker"], "Director");
        let evidence = || ui("get_evidence", json!({"evidence_id":saved["evidence_id"]}));
        cue("Today Revenue increased", 1500, 2300)?;
        let moved = evidence()?;
        assert_eq!(moved["original_source_anchor"], saved["source_anchor"]);
        assert_eq!(moved["source_anchor"]["status"], "moved");
        assert_eq!(moved["source_anchor"]["start"], 6);
        assert_eq!(moved["source_anchor"]["start_ms"], 1500);
        assert!(moved.get("_source_context").is_none());
        ui("index_source", json!({"id":source,"reset":true,"pages":[]}))?;
        assert_eq!(evidence()?["source_anchor"]["status"], "missing");
        Ok(())
    }
}
