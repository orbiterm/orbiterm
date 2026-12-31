//! A whole new list of lines taken over with as few changes as it needs: from an AI, another window, another copy.
use super::*;

impl NoteDoc {
    /// The note made `next` (plain blocks) by the fewest changes: blocks that are the same stay as they are, one that differs
    /// is changed where it is, only what's left over comes and goes. Blocks of a type this version doesn't know stay.
    pub fn replace_all(&mut self, next: &[Block]) {
        let was: std::collections::HashMap<String, String> = self.list().iter().map(|b| (b.id.clone(), b.sig())).collect();
        let old: Vec<Block> = self.list().into_iter().filter(|b| is_known(&b.kind)).collect();
        let key = |b: &Block| format!("{}\u{1}{}\u{1}{}\u{1}{}", b.kind, b.indent, b.checked as u8, b.text);
        let now: Vec<Block> = next.iter().filter(|b| is_known(&b.kind)).cloned().collect();
        let ok: Vec<String> = old.iter().map(key).collect();
        let nk: Vec<String> = now.iter().map(key).collect();
        // The matching ends cut off, then the longest common run of what's between.
        let mut lo = 0;
        while lo < ok.len() && lo < nk.len() && ok[lo] == nk[lo] {
            lo += 1;
        }
        let mut hi = 0;
        while hi < ok.len() - lo && hi < nk.len() - lo && ok[ok.len() - 1 - hi] == nk[nk.len() - 1 - hi] {
            hi += 1;
        }
        let a = &ok[lo..ok.len() - hi];
        let b = &nk[lo..nk.len() - hi];
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        if !a.is_empty() && !b.is_empty() {
            let w = b.len() + 1;
            let mut t = vec![0u32; (a.len() + 1) * w];
            for i in (0..a.len()).rev() {
                for j in (0..b.len()).rev() {
                    t[i * w + j] = if a[i] == b[j] { t[(i + 1) * w + j + 1] + 1 } else { t[(i + 1) * w + j].max(t[i * w + j + 1]) };
                }
            }
            let (mut i, mut j) = (0, 0);
            while i < a.len() && j < b.len() {
                if a[i] == b[j] {
                    pairs.push((i, j));
                    i += 1;
                    j += 1;
                } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
                    i += 1;
                } else {
                    j += 1;
                }
            }
        }
        pairs.push((a.len(), b.len()));
        let doc = self.doc.clone();
        let mut txn = doc.transact_mut_with(self.origin);
        let mut prev: Option<String> = if lo > 0 { Some(old[lo - 1].id.clone()) } else { None };
        let (mut i0, mut j0) = (0, 0);
        for (pi, pj) in pairs {
            let run_a = &old[lo + i0..(lo + pi).max(lo + i0)];
            let run_b = &now[lo + j0..(lo + pj).max(lo + j0)];
            let both = run_a.len().min(run_b.len());
            for k in 0..both {
                self.rewrite(&mut txn, &run_a[k].id, &run_b[k]);
                prev = Some(run_a[k].id.clone());
            }
            for x in &run_a[both..] {
                self.map.remove(&mut txn, &x.id);
            }
            if run_b.len() > both {
                let ids = self.insert_in(&mut txn, prev.as_deref(), &run_b[both..]);
                prev = ids.last().cloned().or(prev);
            }
            if pi < a.len() {
                prev = Some(old[lo + pi].id.clone());
            }
            i0 = pi + 1;
            j0 = pj + 1;
        }
        self.note_edit(&mut txn, &was);
    }

    /// Made `next`, block by block by their ids: the same note as it was written somewhere else meanwhile (while it was being
    /// shared, or by another app on the same folder).
    pub fn follow(&mut self, next: &[Block]) {
        let now: std::collections::HashMap<String, Block> = self.list().into_iter().map(|b| (b.id.clone(), b)).collect();
        let want: HashSet<&str> = next.iter().map(|b| b.id.as_str()).collect();
        let mut prev: Option<String> = None;
        for b in next {
            let Some(had) = now.get(&b.id) else {
                prev = self.insert(prev.as_deref(), std::slice::from_ref(b)).pop().or(prev);
                continue;
            };
            prev = Some(b.id.clone());
            if had.plain() == b.plain() {
                continue;
            }
            if let Some(e) = &b.extra {
                self.set_extra(&b.id, e);
            }
            if is_known(&b.kind) && is_known(&had.kind) {
                let mut txn = self.tx();
                self.rewrite(&mut txn, &b.id, b);
                if let Some(x) = self.text_ref(&txn, &b.id).filter(|_| (&b.hide, &b.show) != (&had.hide, &had.show)) {
                    let mut plain = Attrs::new();
                    plain.insert("h".into(), Any::Null);
                    let n = x.len(&txn);
                    x.format(&mut txn, 0, n, plain);
                    mark(&mut txn, &x, &b.hide, &b.show, 0);
                }
            }
        }
        let gone: Vec<String> = now.into_keys().filter(|id| !want.contains(id.as_str())).collect();
        if !gone.is_empty() {
            self.remove(&gone);
        }
        let order: Vec<String> = self.list().into_iter().map(|b| b.id).collect();
        if order.iter().map(String::as_str).ne(next.iter().map(|b| b.id.as_str())) {
            let mut after: Option<String> = None;
            for b in next.iter().filter(|b| order.contains(&b.id)) {
                self.move_blocks(std::slice::from_ref(&b.id), after.as_deref());
                after = Some(b.id.clone());
            }
        }
    }

    /// An AI's change is told to the note's other writers: who, for whom, when and which blocks, in the document itself (so a
    /// friend who is offline now sees it later). At most five are kept.
    pub(super) fn note_edit(&self, txn: &mut TransactionMut, was: &std::collections::HashMap<String, String>) {
        if self.origin != origin::AI || !self.shared {
            return;
        }
        let hit: Vec<String> = self.map.iter(txn).filter_map(|(id, v)| if let Out::YMap(m) = v { Some(derive(txn, id, &m)) } else { None }).filter(|b| was.get(&b.id) != Some(&b.sig())).map(|b| b.id).take(50).collect();
        if hit.is_empty() {
            return;
        }
        let mut e = Map::new();
        e.insert("by".into(), crate::util::cut16(if self.ai_by.is_empty() { "AI" } else { &self.ai_by }, 24).into());
        e.insert("for".into(), self.account.clone().into());
        e.insert("at".into(), serde_json::json!(orbiterm_base::now_ms().floor()));
        e.insert("blocks".into(), Value::Array(hit.into_iter().map(Value::String).collect()));
        self.edits.insert(txn, new_id(), value_to_any(&Value::Object(e)));
        let mut all: Vec<(String, f64)> = self.edits.iter(txn).map(|(k, v)| (k.to_owned(), if let Out::Any(a) = v { any_to_value(&a).get("at").and_then(Value::as_f64).unwrap_or(0.0) } else { 0.0 })).collect();
        all.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        for (k, _) in all.into_iter().skip(5) {
            self.edits.remove(txn, &k);
        }
    }

    /// The last changes an AI made in this note, newest first.
    pub fn ai_edits(&self) -> Vec<AiEdit> {
        let txn = self.doc.transact();
        let mut out: Vec<AiEdit> = self
            .edits
            .iter(&txn)
            .filter_map(|(_, v)| {
                let Out::Any(a) = v else { return None };
                let v = any_to_value(&a);
                Some(AiEdit {
                    by: v.get("by")?.as_str()?.to_owned(),
                    for_account: v.get("for").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    at: v.get("at").and_then(Value::as_f64).unwrap_or(0.0),
                    blocks: v.get("blocks").and_then(Value::as_array).map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
                })
            })
            .collect();
        out.sort_by(|a, b| b.at.partial_cmp(&a.at).unwrap_or(std::cmp::Ordering::Equal));
        out
    }

    pub(super) fn rewrite(&self, txn: &mut TransactionMut, id: &str, b: &Block) {
        let Some(m) = self.block_map(txn, id) else { return };
        if any_str(m.get(txn, "t")).as_deref() != Some(b.kind.as_str()) {
            m.insert(txn, "t", b.kind.as_str());
        }
        if any_bool(m.get(txn, "c")) != b.checked {
            m.insert(txn, "c", b.checked);
        }
        self.set_indent_in(txn, id, level(b.indent as f64));
        let Some(x) = self.text_ref(txn, id) else { return };
        let (at, del, ins) = diff_text(&x.get_string(txn), &b.text, None);
        if del > 0 {
            x.remove_range(txn, at as u32, del as u32);
        }
        put(txn, &x, at, &ins);
    }
}
