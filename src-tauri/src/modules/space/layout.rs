//! The disk map's blocks: a squarified treemap, two levels deep, small items
//! merged into "Smaller items". Sizes are in whatever units the page asks in.

use serde::Serialize;

use super::classify::{self, Cat, Places};
use super::scan::{Kind, Tree};

/// Most first-level blocks before the rest are merged; each gets at most
/// `MAX_INNER` blocks inside. With the extras, never more than about 400.
const MAX_TOP: usize = 40;
const MAX_INNER: usize = 7;
/// Smallest area for a block of its own, in square units.
const MIN_TOP: f64 = 24.0 * 24.0;
const MIN_INNER: f64 = 14.0 * 14.0;
/// A first-level folder needs this much room before its inside is drawn.
const INNER_W: f64 = 64.0;
const INNER_H: f64 = 52.0;
/// Room left at the top of a folder for its name.
const LABEL: f64 = 18.0;
const PAD: f64 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BlockKind {
    Folder,
    File,
    Game,
    /// Small items (and loose files) merged together.
    More,
    /// Used space the scan couldn't see.
    Unseen,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    /// The node to zoom into or describe; None for merged and unseen blocks.
    pub id: Option<u32>,
    pub name: String,
    pub bytes: u64,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub depth: u8,
    pub cat: Cat,
    pub kind: BlockKind,
    pub hint: Option<String>,
    /// It has blocks of its own to zoom into.
    pub zoom: bool,
    /// Windows wouldn't list (part of) it.
    pub denied: bool,
    /// How many items a `More` block stands for (0: only loose files).
    pub count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

fn worst(row: &[f64], side: f64) -> f64 {
    let s: f64 = row.iter().sum();
    let (max, min) = row.iter().fold((0f64, f64::MAX), |(a, b), &v| (a.max(v), b.min(v)));
    if s <= 0.0 || min <= 0.0 || side <= 0.0 {
        return f64::MAX;
    }
    let s2 = s * s;
    let w2 = side * side;
    (w2 * max / s2).max(s2 / (w2 * min))
}

/// Squarified treemap (Bruls et al.): one rectangle per area, in order.
/// `areas` are largest first and add up to the rectangle's area.
pub fn squarify(areas: &[f64], r: Rect) -> Vec<Rect> {
    let mut out = Vec::with_capacity(areas.len());
    let mut r = r;
    let mut i = 0;
    while i < areas.len() {
        let side = r.w.min(r.h);
        let mut j = i + 1;
        while j < areas.len() && worst(&areas[i..=j], side) <= worst(&areas[i..j], side) {
            j += 1;
        }
        let row = &areas[i..j];
        let sum: f64 = row.iter().sum();
        // The last row takes what's left, so rounding never leaves a gap.
        let last = j == areas.len();
        if r.w >= r.h {
            let thick = if last || r.h <= 0.0 { r.w } else { (sum / r.h).min(r.w) };
            let mut y = r.y;
            for (k, a) in row.iter().enumerate() {
                let h = if k + 1 == row.len() { r.y + r.h - y } else if sum > 0.0 { r.h * a / sum } else { 0.0 };
                out.push(Rect { x: r.x, y, w: thick, h });
                y += h;
            }
            r.x += thick;
            r.w -= thick;
        } else {
            let thick = if last || r.w <= 0.0 { r.h } else { (sum / r.w).min(r.h) };
            let mut x = r.x;
            for (k, a) in row.iter().enumerate() {
                let w = if k + 1 == row.len() { r.x + r.w - x } else if sum > 0.0 { r.w * a / sum } else { 0.0 };
                out.push(Rect { x, y: r.y, w, h: thick });
                x += w;
            }
            r.y += thick;
            r.h -= thick;
        }
        i = j;
    }
    out
}

/// What goes into one rectangle before merging.
#[derive(Clone)]
enum Item {
    Node(u32),
    Unseen(String),
}

/// Keeps the biggest items that are worth a block; the rest (and the folder's
/// loose files, `total` minus the items) become one `More`.
fn pick(items: &[(Item, u64)], total: u64, area: f64, max: usize, min_area: f64) -> (Vec<(Item, u64)>, u64, u32) {
    let per = if total > 0 { area / total as f64 } else { 0.0 };
    let mut kept: Vec<(Item, u64)> = Vec::new();
    for (it, b) in items {
        if kept.len() < max && *b as f64 * per >= min_area {
            kept.push((it.clone(), *b));
        } else {
            break;
        }
    }
    let shown: u64 = kept.iter().map(|(_, b)| b).sum();
    let hidden = (items.len() - kept.len()) as u32;
    (kept, total.saturating_sub(shown), hidden)
}

struct Ctx<'a> {
    t: &'a Tree,
    places: &'a Places,
    out: Vec<Block>,
}

impl Ctx<'_> {
    fn children(&self, i: u32) -> Vec<(Item, u64)> {
        self.t.nodes[i as usize]
            .children
            .iter()
            .filter(|&&c| self.t.nodes[c as usize].bytes > 0)
            .map(|&c| (Item::Node(c), self.t.nodes[c as usize].bytes))
            .collect()
    }

    fn zoomable(&self, i: u32) -> bool {
        let n = &self.t.nodes[i as usize];
        n.kind == Kind::Folder && !n.sealed && n.children.iter().any(|&c| self.t.nodes[c as usize].bytes > 0)
    }

    fn fill(&mut self, items: &[(Item, u64)], total: u64, r: Rect, depth: u8, parent_cat: Cat) {
        let area = r.w * r.h;
        if total == 0 || area <= 0.0 {
            return;
        }
        let (max, min) = if depth == 1 { (MAX_TOP, MIN_TOP) } else { (MAX_INNER, MIN_INNER) };
        let (kept, rest, hidden) = pick(items, total, area, max, min);
        let mut sized: Vec<(Option<Item>, u64)> = kept.into_iter().map(|(i, b)| (Some(i), b)).collect();
        if rest > 0 {
            sized.push((None, rest));
        }
        sized.sort_by_key(|x| std::cmp::Reverse(x.1));
        let areas: Vec<f64> = sized.iter().map(|(_, b)| *b as f64 / total as f64 * area).collect();
        let rects = squarify(&areas, r);
        for ((item, bytes), rc) in sized.into_iter().zip(rects) {
            let b = match item {
                None => Block {
                    id: None,
                    name: "Smaller items".into(),
                    bytes,
                    x: rc.x,
                    y: rc.y,
                    w: rc.w,
                    h: rc.h,
                    depth,
                    cat: parent_cat,
                    kind: BlockKind::More,
                    hint: Some(if hidden > 0 { format!("{hidden} more items, each too small to show.") } else { "Files kept directly in this folder.".into() }),
                    zoom: false,
                    denied: false,
                    count: hidden,
                },
                Some(Item::Unseen(hint)) => Block {
                    id: None,
                    name: "Not looked at".into(),
                    bytes,
                    x: rc.x,
                    y: rc.y,
                    w: rc.w,
                    h: rc.h,
                    depth,
                    cat: Cat::Other,
                    kind: BlockKind::Unseen,
                    hint: Some(hint),
                    zoom: false,
                    denied: false,
                    count: 0,
                },
                Some(Item::Node(i)) => {
                    let n = &self.t.nodes[i as usize];
                    let cat = self.places.cat(self.t, i);
                    let kind = match n.kind {
                        Kind::File => BlockKind::File,
                        _ if n.sealed => BlockKind::Game,
                        _ => BlockKind::Folder,
                    };
                    Block {
                        id: Some(i),
                        name: n.name.to_string(),
                        bytes,
                        x: rc.x,
                        y: rc.y,
                        w: rc.w,
                        h: rc.h,
                        depth,
                        cat,
                        kind,
                        hint: classify::hint(self.t, i, cat).map(str::to_string),
                        zoom: self.zoomable(i),
                        denied: n.denied,
                        count: 0,
                    }
                }
            };
            let inner = depth == 1 && b.kind == BlockKind::Folder && b.zoom && rc.w >= INNER_W && rc.h >= INNER_H;
            let (id, cat) = (b.id, b.cat);
            self.out.push(b);
            if let (true, Some(i)) = (inner, id) {
                let kids = self.children(i);
                let r2 = Rect { x: rc.x + PAD, y: rc.y + LABEL, w: rc.w - 2.0 * PAD, h: rc.h - LABEL - PAD };
                self.fill(&kids, self.t.nodes[i as usize].bytes, r2, 2, cat);
            }
        }
    }
}

/// Blocks for folder `node` in a `w` by `h` area. `unseen` (bytes and why)
/// is drawn alongside the drive's own folders when looking at the drive.
pub fn layout(t: &Tree, places: &Places, node: u32, w: f64, h: f64, unseen: Option<(u64, String)>) -> Vec<Block> {
    let mut c = Ctx { t, places, out: Vec::new() };
    let mut items = c.children(node);
    let mut total = t.nodes[node as usize].bytes;
    if let Some((b, why)) = unseen.filter(|(b, _)| *b > 0) {
        items.push((Item::Unseen(why), b));
        items.sort_by_key(|x| std::cmp::Reverse(x.1));
        total += b;
    }
    let cat = places.cat(t, node);
    c.fill(&items, total, Rect { x: 0.0, y: 0.0, w: w.max(0.0), h: h.max(0.0) }, 1, cat);
    c.out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::space::scan::{Node, NO_PARENT};

    fn add(t: &mut Tree, parent: u32, name: &str, bytes: u64) -> u32 {
        let i = t.nodes.len() as u32;
        t.nodes.push(Node { name: name.into(), parent, kind: Kind::Folder, bytes, children: vec![], denied: false, sealed: false });
        t.nodes[parent as usize].children.push(i);
        let mut p = parent;
        while p != NO_PARENT {
            t.nodes[p as usize].bytes += bytes;
            p = t.nodes[p as usize].parent;
        }
        i
    }

    fn root() -> Tree {
        let mut t = Tree::default();
        t.nodes.push(Node { name: "C:".into(), parent: NO_PARENT, kind: Kind::Folder, bytes: 0, children: vec![], denied: false, sealed: false });
        t
    }

    fn overlap(a: &Block, b: &Block) -> bool {
        let e = 1e-6;
        a.x + e < b.x + b.w && b.x + e < a.x + a.w && a.y + e < b.y + b.h && b.y + e < a.y + a.h
    }

    #[test]
    fn squarify_fills_the_rectangle_exactly() {
        let areas = [6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0];
        let r = squarify(&areas, Rect { x: 0.0, y: 0.0, w: 6.0, h: 4.0 });
        assert_eq!(r.len(), areas.len());
        for (a, rc) in areas.iter().zip(&r) {
            assert!((rc.w * rc.h - a).abs() < 1e-9, "{rc:?} should be {a}");
            assert!(rc.x >= -1e-9 && rc.y >= -1e-9 && rc.x + rc.w <= 6.0 + 1e-9 && rc.y + rc.h <= 4.0 + 1e-9);
        }
    }

    #[test]
    fn blocks_stay_inside_never_overlap_and_match_their_bytes() {
        let mut t = root();
        let mut seed = 7u64;
        for i in 0..300 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let f = add(&mut t, 0, &format!("f{i}"), 1 + (seed >> 40) % 50_000_000);
            // A few big folders, as on a real drive, so some get blocks inside.
            let heavy = if i < 4 { 400_000_000 } else { 0 };
            for k in 0..20 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                add(&mut t, f, &format!("g{k}"), 1 + heavy + (seed >> 44) % 9_000_000);
            }
        }
        // Loose files in the drive root.
        t.nodes[0].bytes += 123_456_789;
        let (w, h) = (900.0, 520.0);
        let b = layout(&t, &Places::default(), 0, w, h, Some((2_000_000_000, "why".into())));
        assert!(b.len() <= 400, "{} blocks", b.len());
        let top: Vec<&Block> = b.iter().filter(|x| x.depth == 1).collect();
        assert!(top.len() <= MAX_TOP + 2);
        let total = t.nodes[0].bytes + 2_000_000_000;
        assert_eq!(top.iter().map(|x| x.bytes).sum::<u64>(), total, "merged blocks add up");
        for x in &top {
            assert!(x.x >= -1e-6 && x.y >= -1e-6 && x.x + x.w <= w + 1e-6 && x.y + x.h <= h + 1e-6, "{x:?}");
            let want = x.bytes as f64 / total as f64 * w * h;
            assert!((x.w * x.h - want).abs() < 1e-6 * w * h, "{} area", x.name);
        }
        for (k, a) in top.iter().enumerate() {
            for c in &top[k + 1..] {
                assert!(!overlap(a, c), "{} overlaps {}", a.name, c.name);
            }
        }
        assert_eq!(top.iter().filter(|x| x.kind == BlockKind::Unseen).count(), 1);
        assert_eq!(top.iter().filter(|x| x.kind == BlockKind::More).count(), 1);
        // Inside blocks sit in their parent's box below the label.
        let inner: Vec<&Block> = b.iter().filter(|x| x.depth == 2).collect();
        assert!(!inner.is_empty());
        for x in inner {
            assert!(top.iter().any(|p| x.x >= p.x - 1e-6 && x.x + x.w <= p.x + p.w + 1e-6 && x.y >= p.y + LABEL - 1e-6 && x.y + x.h <= p.y + p.h + 1e-6));
        }
    }

    #[test]
    fn games_and_files_have_no_inside() {
        let mut t = root();
        let g = add(&mut t, 0, "Quest", 900);
        t.nodes[g as usize].sealed = true;
        let f = add(&mut t, 0, "big.bin", 100);
        t.nodes[f as usize].kind = Kind::File;
        let b = layout(&t, &Places::default(), 0, 400.0, 300.0, None);
        assert_eq!(b.len(), 2);
        let game = b.iter().find(|x| x.name == "Quest").unwrap();
        assert_eq!((game.kind, game.zoom, game.cat), (BlockKind::Game, false, Cat::Games));
        assert_eq!(b.iter().find(|x| x.name == "big.bin").unwrap().kind, BlockKind::File);
    }

    #[test]
    fn empty_and_tiny_areas_draw_nothing_wrong() {
        let t = root();
        assert!(layout(&t, &Places::default(), 0, 400.0, 300.0, None).is_empty());
        let mut t = root();
        add(&mut t, 0, "a", 10);
        assert!(layout(&t, &Places::default(), 0, 0.0, 0.0, None).is_empty());
        let one = layout(&t, &Places::default(), 0, 5.0, 5.0, None);
        assert_eq!(one.len(), 1, "too small for a block of its own: one merged block");
        assert_eq!(one[0].kind, BlockKind::More);
    }
}
