//! What she can stand on: the windows' edges, the terminals and the buttons she may tap.
use super::*;

#[derive(Clone, Debug)]
pub(super) struct Terminal {
    pub(super) id: String,
    pub(super) sid: String,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) w: f64,
    pub(super) h: f64,
    pub(super) status: String,
    pub(super) can_close: bool,
    pub(super) close: Option<(f64, f64, f64, f64)>,
}

pub(super) fn parse_terminals(list: Option<&Value>) -> Vec<Terminal> {
    let Some(Value::Array(a)) = list else { return Vec::new() };
    a.iter()
        .filter(|t| t.is_object())
        .map(|t| Terminal {
            id: t.get("id").map(value_text).unwrap_or_default(),
            sid: t.get("sid").map(value_text).unwrap_or_default(),
            x: field(t, "x"),
            y: field(t, "y"),
            w: field(t, "w"),
            h: field(t, "h"),
            status: t.get("status").and_then(Value::as_str).unwrap_or_default().to_owned(),
            can_close: t.get("canClose") != Some(&Value::Bool(false)),
            close: t.get("close").filter(|c| c.is_object()).map(|c| (field(c, "x"), field(c, "y"), field(c, "w"), field(c, "h"))),
        })
        .collect()
}

#[derive(Clone, Debug)]
pub(super) struct Platform {
    pub(super) id: String,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) w: f64,
    pub(super) wid: Option<Value>,
    pub(super) wx: f64,
    pub(super) wy: f64,
}

pub(super) fn parse_platforms(list: Option<&Value>) -> Vec<Platform> {
    let Some(Value::Array(a)) = list else { return Vec::new() };
    a.iter()
        .filter(|p| p.is_object())
        .map(|p| Platform {
            id: p.get("id").map(value_text).unwrap_or_default(),
            x: field(p, "x"),
            y: field(p, "y"),
            w: field(p, "w"),
            wid: p.get("wid").filter(|v| truthy(Some(v))).cloned(),
            wx: field(p, "wx"),
            wy: field(p, "wy"),
        })
        .collect()
}

#[derive(Clone, Debug)]
pub(super) struct NavTarget {
    pub(super) id: String,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) w: f64,
    pub(super) h: f64,
}

pub(super) fn parse_nav(list: Option<&Value>) -> Vec<NavTarget> {
    let Some(Value::Array(a)) = list else { return Vec::new() };
    a.iter()
        .filter(|p| p.is_object())
        .map(|p| NavTarget { id: p.get("id").map(value_text).unwrap_or_default(), x: field(p, "x"), y: field(p, "y"), w: field(p, "w"), h: field(p, "h") })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum SurfKind {
    Panel,
    Term,
    Floor,
}

/// Somewhere she can stand: the top edge of a window piece or a terminal, or the floor.
#[derive(Clone, Debug)]
pub(super) struct Surface {
    pub(super) id: String,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) w: f64,
    pub(super) kind: SurfKind,
}

impl Brain {
    pub(super) fn all_surfaces(&self) -> Vec<Surface> {
        let floor = self.bottom_y();
        let mut out = Vec::new();
        for p in &self.platforms {
            if p.w < 48.0 {
                continue;
            }
            if p.y < MIN_STAND_Y || p.y > floor - 8.0 {
                continue;
            }
            let id = if p.id.is_empty() { format!("p:{},{}", fmt_num(p.x), fmt_num(p.y)) } else { p.id.clone() };
            out.push(Surface { id, x: p.x, y: p.y, w: p.w, kind: SurfKind::Panel });
        }
        for t in &self.terminals {
            if t.w < 60.0 {
                continue;
            }
            let ty = t.y + 6.0;
            if ty < MIN_STAND_Y || ty > floor - 8.0 {
                continue;
            }
            out.push(Surface { id: format!("term:{}", t.id), x: t.x, y: ty, w: t.w, kind: SurfKind::Term });
        }
        out
    }

    pub(super) fn surface_by_id(&self, id: &str) -> Option<Surface> {
        self.all_surfaces().into_iter().find(|s| s.id == id)
    }

    pub(super) fn cur_surface(&self) -> Option<Surface> {
        self.current_plat_id.as_deref().and_then(|id| self.surface_by_id(id))
    }

    pub(super) fn find_surface_below(&self, x: f64, from_y: f64) -> Surface {
        let mut best: Option<Surface> = None;
        for s in self.all_surfaces() {
            if s.y < from_y - 6.0 {
                continue;
            }
            if x < s.x + 12.0 || x > s.x + s.w - 12.0 {
                continue;
            }
            if best.as_ref().is_none_or(|b| s.y < b.y) {
                best = Some(s);
            }
        }
        best.unwrap_or(Surface { id: "__floor__".into(), x: 0.0, y: self.bottom_y(), w: self.vw(), kind: SurfKind::Floor })
    }

    /// Does the screen edge (dir -1 left, +1 right) have a neighbour that meets it at height y? loose: any neighbour is enough.
    pub(super) fn edge_open(&self, dir: i32, y: f64, loose: bool) -> bool {
        let list = if dir < 0 { &self.screen.left } else { &self.screen.right };
        if loose {
            return !list.is_empty();
        }
        list.iter().any(|r| y >= r.0 + 20.0 && y <= r.1 + 2.0)
    }

    pub(super) fn find_terminal(&self, sid_or_id: Option<&str>) -> Option<Terminal> {
        let k = sid_or_id.filter(|s| !s.is_empty())?;
        self.terminals.iter().find(|t| t.id == k || t.sid == k).cloned()
    }

    /// The x range she can walk on where she stands (the floor or a surface top at her height), or None in the air.
    pub(super) fn support_under(&self) -> Option<(f64, f64)> {
        let lo = EDGE_MARGIN;
        let hi = EDGE_MARGIN.max(self.vw() - EDGE_MARGIN);
        if (self.pos.y - self.bottom_y()).abs() <= 2.0 {
            return Some((lo, hi));
        }
        for s in self.all_surfaces() {
            if (s.y - self.pos.y).abs() <= 2.0 && self.pos.x >= s.x + 10.0 && self.pos.x <= s.x + s.w - 10.0 {
                return Some((lo.max(s.x + 10.0), hi.min(s.x + s.w - 10.0)));
            }
        }
        None
    }

    pub(super) fn validate_current_platform(&mut self) {
        if self.dragging || self.phys.active || self.waiting_term_id.is_some() || self.mode != Mode::Idle || self.current_plat_id.is_none() || self.pending_hide.is_some() || self.grab.is_some() {
            return;
        }
        match self.cur_surface() {
            Some(s) if !(self.pos.x < s.x + 10.0 || self.pos.x > s.x + s.w - 10.0 || s.y > self.pos.y + 12.0) => {
                if (s.y - self.pos.y).abs() <= 12.0 {
                    if (s.y - self.pos.y).abs() > 0.5 {
                        self.need_spring_reset = true;
                    }
                    self.pos.y = s.y;
                    self.pos.ty = s.y;
                }
            }
            _ => self.start_fall(false),
        }
    }

    pub(super) fn handle_resize(&mut self) {
        let (px, py) = self.clamp_pos(self.pos.x, self.pos.y);
        if px != self.pos.x || py != self.pos.y {
            self.need_spring_reset = true;
        }
        self.pos.x = px;
        self.pos.y = py;
        let (tx, ty) = self.clamp_pos(self.pos.tx, self.pos.ty);
        self.pos.tx = tx;
        self.pos.ty = ty;
        self.validate_current_platform();
    }

    pub(super) fn on_platforms(&mut self, ev: &Value) {
        // If she stands on another app's window and that window moved, she moves with it. The visible pieces' ids shift when
        // a window in front moves, so the piece she stands on is picked again by overlap with her x.
        let win_top = |list: &[Platform], wid: &Value| list.iter().find(|q| q.wid.as_ref() == Some(wid)).map(|p| (p.wx, p.wy));
        let prev_wid: Option<Value> = match &self.current_plat_id {
            Some(id) if id.starts_with("win:") => self.platforms.iter().find(|q| &q.id == id).and_then(|q| q.wid.clone()),
            _ => None,
        };
        let prev_top = prev_wid.as_ref().and_then(|w| win_top(&self.platforms, w));
        self.platforms = parse_platforms(ev.get("list"));
        self.nav_targets = parse_nav(ev.get("nav"));
        let now_top = prev_wid.as_ref().and_then(|w| win_top(&self.platforms, w));
        if let (Some(wid), Some(now_top)) = (&prev_wid, now_top) {
            if !self.dragging && !self.phys.active {
                if let Some(prev_top) = prev_top {
                    if now_top.0 != prev_top.0 || now_top.1 != prev_top.1 {
                        let ddx = now_top.0 - prev_top.0;
                        if ddx.abs() + (now_top.1 - prev_top.1).abs() > 120.0 {
                            self.need_spring_reset = true;
                        }
                        self.pos.x += ddx;
                        self.pos.tx += ddx;
                        self.pos.y = now_top.1;
                        self.pos.ty = now_top.1;
                        if let Some(pj) = self.pending_jump.as_mut() {
                            pj.edge_x += ddx;
                        }
                    }
                }
                let px = self.pos.x;
                if let Some(piece) = self.platforms.iter().find(|q| q.wid.as_ref() == Some(wid) && px >= q.x + 10.0 && px <= q.x + q.w - 10.0) {
                    self.current_plat_id = Some(piece.id.clone());
                }
            }
        }
        self.validate_current_platform();
    }
}
