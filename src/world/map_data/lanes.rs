//! 車道網：每一段路的每一線車道在路口之間各是一條車道段，路口裡由連接線接起來。
//! 由路網與斷面推算，不存

use bevy::prelude::*;
use serde::Deserialize;

use super::file::{OneWay, RoadAxis, RoadKind};
use super::geometry::JUNCTION_EPSILON;
use super::lane_paths::{right_of, LanePath, PathPoint};
use super::layout::MapLayout;
use super::placement::Side;
use super::section::{Lane, Section};
use super::signal_sites::{along_sign, axis_of, point, right_sign, STOP_LINE_SETBACK};
use super::surfaces::{remaining, Entry};

/// 轉彎的半徑至少要這麼大（公尺）：轉進最靠近轉彎那一側、半徑夠大的那一線
pub const MIN_TURN_RADIUS: f32 = 4.5;

/// 轉彎時車身中心離轉角的路緣至少這麼遠（公尺）：公車寬度的一半再留 5 cm
const TURN_CLEARANCE: f32 = 1.45;

/// 迴轉前先開過交會路的路緣多遠（公尺）才開始轉：車身繞得過分隔島的端點，
/// 又留得出地方給旁邊那一線並排迴轉（這個值越大，兩條弧的頂端靠得越近）
const U_TURN_PAST_CURB: f32 = 0.3;

/// 路段接縫兩邊車道數不同時，用上游這麼長的一段（公尺）移到下游的車道
const SEAM_TAPER: f32 = 20.0;

/// 在路口怎麼走
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Turn {
    Straight,
    Right,
    Left,
    /// 迴轉
    Back,
}

/// 車道段上的一條停止線
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaneStop {
    /// 停止線上游邊的沿路距離
    pub at: f32,
    /// `MapLayout::signal_sites` 的索引
    pub site: usize,
    /// 那個號誌點的 `approaches` 的索引
    pub approach: usize,
}

/// 一條車道段：一線車道在兩個路口（或地圖邊界）之間的那一截
#[derive(Debug, Clone, PartialEq)]
pub struct LaneStrip {
    /// `MapLayout::segments` 的索引
    pub segment: usize,
    pub heading: Side,
    /// 車道的橫向範圍（由小到大）
    pub across: (f32, f32),
    pub path: LanePath,
    /// 左邊、右邊同方向的車道段（同一塊車行道）
    pub left: Option<usize>,
    pub right: Option<usize>,
    /// 沿路的停止線，由近到遠
    pub stops: Vec<LaneStop>,
    /// 終點接到的路口；開到地圖邊界或路段接縫的是 None
    pub junction: Option<usize>,
    /// 走得通：從這裡（可以換到旁邊的車道）一直開得下去，不會開到地圖邊界
    pub open: bool,
}

/// 一條連接線：路口裡（或路段接縫）從一條車道段到另一條
#[derive(Debug, Clone, PartialEq)]
pub struct LaneLink {
    pub from: usize,
    pub to: usize,
    pub turn: Turn,
    pub path: LanePath,
    /// 地上的箭頭畫不畫這個方向。直行只通到地圖邊界、沒換到邊上那一線的車也跟著轉的，不畫
    pub marked: bool,
}

/// 整張圖的車道網
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaneNetwork {
    pub strips: Vec<LaneStrip>,
    pub links: Vec<LaneLink>,
    /// 每一個路口的兩條路名（南北向、東西向），`LaneStrip::junction` 是這裡的索引
    pub junctions: Vec<[String; 2]>,
}

/// 兩條有車行道的路交會的地方
struct JunctionBox {
    /// 路名（南北向、東西向）
    streets: [String; 2],
    /// 中心（x 是南北向路的 X、y 是東西向路的 Z）
    center: Vec2,
    /// 南北向路的車行道（X 的範圍）、東西向路的車行道（Z 的範圍）
    carriageways: [(f32, f32); 2],
    /// 南北向路、東西向路的兩條立面線
    facades: [(f32, f32); 2],
    /// 交會路只接到主路一側時：主路的方向，和接到的那一塊車行道。其他幾塊之間的分隔島在這裡沒有開口
    one_sided: Option<(RoadAxis, (f32, f32))>,
}

impl JunctionBox {
    /// axis 方向的路在這個路口斷開的沿路範圍：交會路的路緣再往外到停止線
    fn along(&self, axis: RoadAxis) -> (f32, f32) {
        let (lo, hi) = self.cross_carriageway(axis);
        (lo - STOP_LINE_SETBACK, hi + STOP_LINE_SETBACK)
    }

    /// axis 方向的路段停在交會路的立面線上時，車行道接到路口：路段的沿路範圍往前延伸到 `along` 的邊緣
    fn reach(&self, axis: RoadAxis, (from, to): (f32, f32)) -> (f32, f32) {
        let (facade_lo, facade_hi) = match axis {
            RoadAxis::NorthSouth => self.facades[1],
            RoadAxis::EastWest => self.facades[0],
        };
        let (lo, hi) = self.along(axis);
        (
            if near(from, facade_hi) {
                from.min(hi)
            } else {
                from
            },
            if near(to, facade_lo) { to.max(lo) } else { to },
        )
    }

    /// 和 axis 方向的路交會的那條路的車行道
    fn cross_carriageway(&self, axis: RoadAxis) -> (f32, f32) {
        match axis {
            RoadAxis::NorthSouth => self.carriageways[1],
            RoadAxis::EastWest => self.carriageways[0],
        }
    }

    /// 從 from 開進路口、從 to 開出去，中間不用越過分隔島
    fn connects(&self, from: &Draft, to: &Draft) -> bool {
        let Some((main, reached)) = self.one_sided else {
            return true;
        };
        let on_main = |d: &Draft| axis_of(d.strip.heading) == main;
        match (on_main(from), on_main(to)) {
            (true, true) => near(from.carriageway.0, to.carriageway.0),
            (true, false) => near(from.carriageway.0, reached.0),
            (false, true) => near(to.carriageway.0, reached.0),
            (false, false) => true,
        }
    }

    /// 往 heading 迴轉時，圓弧最遠的地方仍在交會路車行道裡的最大半徑
    fn widest_u_turn(&self, heading: Side) -> f32 {
        let (lo, hi) = self.cross_carriageway(axis_of(heading));
        hi - lo - U_TURN_PAST_CURB - TURN_CLEARANCE
    }

    fn is_on(&self, axis: RoadAxis, road_at: f32) -> bool {
        let at = match axis {
            RoadAxis::NorthSouth => self.center.x,
            RoadAxis::EastWest => self.center.y,
        };
        near(at, road_at)
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= JUNCTION_EPSILON
}

/// 在 axis 方向的路上，沿路座標往 dir 變化的車朝哪一邊開
fn heading_of(axis: RoadAxis, dir: OneWay) -> Side {
    match (axis, dir) {
        (RoadAxis::NorthSouth, OneWay::Increasing) => Side::South,
        (RoadAxis::NorthSouth, OneWay::Decreasing) => Side::North,
        (RoadAxis::EastWest, OneWay::Increasing) => Side::East,
        (RoadAxis::EastWest, OneWay::Decreasing) => Side::West,
    }
}

/// 往 heading 開的車做完 turn 之後朝哪一邊
fn heading_after(heading: Side, turn: Turn) -> Side {
    let right = match heading {
        Side::North => Side::East,
        Side::East => Side::South,
        Side::South => Side::West,
        Side::West => Side::North,
    };
    match turn {
        Turn::Straight => heading,
        Turn::Right => right,
        Turn::Left => right.opposite(),
        Turn::Back => heading.opposite(),
    }
}

/// 車身中心離轉角的路緣一直保持 `TURN_CLEARANCE` 以上的最大轉彎半徑：
/// 進、出的車道中心離轉彎那一側的路緣各是 d_in、d_out
fn widest_turn(d_in: f32, d_out: f32) -> f32 {
    let (a, b) = (d_in - TURN_CLEARANCE, d_out - TURN_CLEARANCE);
    a + b + TURN_CLEARANCE + (2.0 * a.max(0.0) * b.max(0.0)).sqrt()
}

/// 每一對有車行道的路的路口，順序同 `MapLayout::crossings`（同一個路口只算一次）
fn junction_boxes(layout: &MapLayout) -> Vec<JunctionBox> {
    let mut boxes: Vec<JunctionBox> = Vec::new();
    for crossing in &layout.crossings {
        let (a, b) = (crossing.main, crossing.other);
        let (ns, ew) = match layout.segments[a].axis {
            RoadAxis::NorthSouth => (a, b),
            RoadAxis::EastWest => (b, a),
        };
        let (Some(ns_span), Some(ew_span)) = (
            layout.sections[ns].carriageway_span(),
            layout.sections[ew].carriageway_span(),
        ) else {
            continue;
        };
        let center = Vec2::new(layout.segments[ns].at, layout.segments[ew].at);
        if !boxes
            .iter()
            .any(|j| near(j.center.x, center.x) && near(j.center.y, center.y))
        {
            let facades = [ns, ew].map(|i| {
                let seg = &layout.segments[i];
                (seg.at - seg.width / 2.0, seg.at + seg.width / 2.0)
            });
            let (main, section) = (crossing.main, &layout.sections[crossing.main]);
            let mut carriageways = section.bands.iter().filter(|b| b.is_carriageway());
            let reached = match crossing.entry {
                Entry::Through => None,
                Entry::FromLow => carriageways.next(),
                Entry::FromHigh => carriageways.next_back(),
            };
            boxes.push(JunctionBox {
                streets: [ns, ew].map(|i| layout.segments[i].street.clone()),
                center,
                carriageways: [ns_span, ew_span],
                facades,
                one_sided: reached.map(|b| (layout.segments[main].axis, (b.lo, b.hi))),
            });
        }
    }
    boxes
}

/// 建車道網時，車道段另外要記的東西
struct Draft {
    strip: LaneStrip,
    /// 起點接到的路口
    from_junction: Option<usize>,
    /// 屬於斷面的第幾條車行道，和它的橫向範圍
    band: usize,
    carriageway: (f32, f32),
    /// 終點離路段接縫還有 `SEAM_TAPER`，接縫的另一邊有車道
    before_seam: bool,
}

impl Draft {
    /// 橫向位置，往右手邊變大
    fn rightward(&self) -> f32 {
        let (lo, hi) = self.strip.across;
        f32::midpoint(lo, hi) * right_sign(self.strip.heading)
    }

    /// 車道中心離這塊車行道 side 那一側邊緣的距離
    fn to_edge(&self, side: Side) -> f32 {
        let (lo, hi) = self.carriageway;
        let edge = if along_sign(side) > 0.0 { hi } else { lo };
        (across_of(axis_of(self.strip.heading), self.start()) - edge).abs()
    }

    fn end(&self) -> Vec2 {
        self.strip.path.at(self.strip.path.length()).pos
    }

    fn start(&self) -> Vec2 {
        self.strip.path.at(0.0).pos
    }
}

/// 每一段路的每一線車道，被路口切成一條一條
fn draft_strips(layout: &MapLayout, junctions: &[JunctionBox]) -> Vec<Draft> {
    let mut drafts = Vec::new();
    for (segment, (seg, section)) in layout.segments.iter().zip(&layout.sections).enumerate() {
        let on_this_road: Vec<(usize, (f32, f32))> = junctions
            .iter()
            .enumerate()
            .filter(|(_, j)| j.is_on(seg.axis, seg.at))
            .map(|(k, j)| (k, j.along(seg.axis)))
            .collect();
        let range = on_this_road
            .iter()
            .fold((seg.from, seg.to), |range, &(k, _)| {
                junctions[k].reach(seg.axis, range)
            });
        // 沿路座標 at 的另一邊接著同一條路的另一段車行段
        let seam_at = |at: f32| {
            layout.segments.iter().any(|other| {
                other.axis == seg.axis
                    && near(other.at, seg.at)
                    && other.kind == RoadKind::Asphalt
                    && (near(other.from, at) || near(other.to, at))
                    && !(near(other.from, seg.from) && near(other.to, seg.to))
            })
        };
        for (lo, hi) in remaining(range, on_this_road.iter().map(|(_, r)| *r)) {
            let at_lo = on_this_road
                .iter()
                .find(|(_, r)| near(r.1, lo))
                .map(|(k, _)| *k);
            let at_hi = on_this_road
                .iter()
                .find(|(_, r)| near(r.0, hi))
                .map(|(k, _)| *k);
            for (band, carriageway, lane) in lanes_of(section) {
                let heading = heading_of(seg.axis, lane.dir);
                let forward = along_sign(heading) > 0.0;
                let (start, end) = if forward { (lo, hi) } else { (hi, lo) };
                let (from_junction, junction) = if forward {
                    (at_lo, at_hi)
                } else {
                    (at_hi, at_lo)
                };
                let before_seam = junction.is_none() && seam_at(end);
                let end = if before_seam {
                    end - along_sign(heading) * SEAM_TAPER
                } else {
                    end
                };
                let at = |along: f32| point(seg.axis, along, lane.center());
                drafts.push(Draft {
                    strip: LaneStrip {
                        segment,
                        heading,
                        across: (lane.lo, lane.hi),
                        path: LanePath::line(at(start), at(end)),
                        left: None,
                        right: None,
                        stops: Vec::new(),
                        junction,
                        open: false,
                    },
                    from_junction,
                    band,
                    carriageway,
                    before_seam,
                });
            }
        }
    }
    drafts
}

/// 斷面上的每一線車道，和它屬於第幾條、那一條的橫向範圍
fn lanes_of(section: &Section) -> impl Iterator<Item = (usize, (f32, f32), Lane)> + '_ {
    section.bands.iter().enumerate().flat_map(|(k, band)| {
        band.lanes(section.axis)
            .into_iter()
            .map(move |lane| (k, (band.lo, band.hi), lane))
    })
}

/// 同一塊車行道、同方向、同一截的相鄰車道
fn join_neighbours(drafts: &mut [Draft]) {
    let beside = |of: &Draft, sign: f32, drafts: &[Draft]| {
        drafts.iter().position(|d| {
            let (a, b) = (&of.strip, &d.strip);
            a.segment == b.segment
                && of.band == d.band
                && a.heading == b.heading
                && near(
                    of.start().dot(a.heading.outward()),
                    d.start().dot(a.heading.outward()),
                )
                && if sign > 0.0 {
                    near(a.across.1, b.across.0)
                } else {
                    near(a.across.0, b.across.1)
                }
        })
    };
    for i in 0..drafts.len() {
        let right = right_sign(drafts[i].strip.heading);
        let (r, l) = (
            beside(&drafts[i], right, drafts),
            beside(&drafts[i], -right, drafts),
        );
        drafts[i].strip.right = r;
        drafts[i].strip.left = l;
    }
}

/// 每條車道段沿路的停止線
fn place_stops(layout: &MapLayout, drafts: &mut [Draft]) {
    let sites = layout.signal_sites();
    for draft in drafts {
        let strip = &mut draft.strip;
        let start = strip.path.at(0.0).pos;
        for (site, signal) in sites.iter().enumerate() {
            for (approach, a) in signal.approaches.iter().enumerate() {
                let at = a.distance_to_stop(start);
                if a.heading == strip.heading
                    && a.covers(start)
                    && (-JUNCTION_EPSILON..=strip.path.length() + JUNCTION_EPSILON).contains(&at)
                {
                    strip.stops.push(LaneStop { at, site, approach });
                }
            }
        }
        strip.stops.sort_by(|a, b| a.at.total_cmp(&b.at));
    }
}

/// 路口裡的連接線
fn junction_links(junctions: &[JunctionBox], drafts: &[Draft]) -> Vec<LaneLink> {
    let mut links = Vec::new();
    for (from, draft) in drafts.iter().enumerate() {
        let Some(junction) = draft.strip.junction else {
            continue;
        };
        let heading = draft.strip.heading;
        // 同一個方向開到這個路口的每一線
        let abreast = || {
            drafts.iter().filter(|d| {
                d.strip.junction == Some(junction)
                    && d.strip.heading == heading
                    && d.strip.segment == draft.strip.segment
            })
        };
        let outermost = abreast().all(|d| d.rightward() <= draft.rightward());
        let innermost = abreast().all(|d| d.rightward() >= draft.rightward());
        for turn in [Turn::Straight, Turn::Right, Turn::Left, Turn::Back] {
            let allowed = match turn {
                Turn::Straight => true,
                Turn::Right => outermost,
                Turn::Left => innermost,
                // 兩個方向之間要隔著分隔島：對向車道在另一塊車行道上
                Turn::Back => {
                    innermost
                        && !drafts.iter().any(|d| {
                            d.strip.segment == draft.strip.segment
                                && d.band == draft.band
                                && d.strip.heading == heading.opposite()
                        })
                }
            };
            if !allowed {
                continue;
            }
            let out = heading_after(heading, turn);
            let exits: Vec<usize> = (0..drafts.len())
                .filter(|&i| {
                    drafts[i].from_junction == Some(junction)
                        && drafts[i].strip.heading == out
                        && junctions[junction].connects(draft, &drafts[i])
                })
                .collect();
            if let Some((to, path)) = best_exit(&junctions[junction], draft, turn, &exits, drafts) {
                links.push(LaneLink {
                    from,
                    to,
                    turn,
                    path,
                    marked: true,
                });
            }
        }
    }
    links
}

/// 做 turn 時接到 exits 裡的哪一條，和那條連接線的路徑；沒有路可接是 None
fn best_exit(
    junction: &JunctionBox,
    draft: &Draft,
    turn: Turn,
    exits: &[usize],
    drafts: &[Draft],
) -> Option<(usize, LanePath)> {
    let heading = draft.strip.heading;
    let forward = heading.outward();
    let start = draft.end();
    let sideways = |i: usize| right_of(forward).dot(drafts[i].start() - start);
    if turn == Turn::Straight {
        let to = nearest(exits, sideways)?;
        return Some((to, LanePath::shift(start, forward, drafts[to].start())));
    }
    let out = heading_after(heading, turn);
    // 離轉彎那一側由近到遠：右轉、左轉是離交會路近側路緣的距離，迴轉是離自己這一線的距離
    let curb_ahead = near_side(junction.cross_carriageway(axis_of(heading)), heading);
    let reach = |i: usize| match turn {
        Turn::Back => sideways(i).abs(),
        _ => (across_of(axis_of(out), drafts[i].start()) - curb_ahead).abs(),
    };
    let radius = |i: usize| {
        if turn == Turn::Back {
            return (reach(i) / 2.0).min(junction.widest_u_turn(heading));
        }
        // 彎內側的兩個轉角：自己這塊車行道的邊緣×交會路的近側路緣，
        // 和自己這條路的路緣×要轉進的那塊車行道的邊緣。沒有分隔島時是同一個
        let own_curb = far_side(junction.cross_carriageway(axis_of(out)), out);
        let to_own_curb = (across_of(axis_of(heading), start) - own_curb).abs();
        let into = &drafts[i];
        widest_turn(draft.to_edge(out), reach(i))
            .min(widest_turn(to_own_curb, into.to_edge(heading.opposite())))
            // 圓弧不能伸出路口方塊
            .min(to_own_curb + STOP_LINE_SETBACK)
            .min(reach(i) + STOP_LINE_SETBACK)
    };
    let to = exits
        .iter()
        .copied()
        .filter(|&i| radius(i) >= MIN_TURN_RADIUS)
        .min_by(|&a, &b| reach(a).total_cmp(&reach(b)))
        .or_else(|| {
            exits
                .iter()
                .copied()
                .max_by(|&a, &b| radius(a).total_cmp(&radius(b)))
        })?;
    let end = drafts[to].start();
    let path = if turn == Turn::Back {
        u_turn(start, forward, end, radius(to))
    } else {
        LanePath::turn(start, forward, end, out.outward(), radius(to))
    };
    Some((to, path))
}

fn u_turn(from: Vec2, heading: Vec2, to: Vec2, radius: f32) -> LanePath {
    LanePath::u_turn(
        from,
        heading,
        to,
        STOP_LINE_SETBACK + U_TURN_PAST_CURB,
        radius,
    )
}

/// 往 heading 開時，先碰到的那一邊
fn near_side((lo, hi): (f32, f32), heading: Side) -> f32 {
    if along_sign(heading) > 0.0 {
        lo
    } else {
        hi
    }
}

/// 往 heading 開時，後碰到的那一邊
fn far_side(range: (f32, f32), heading: Side) -> f32 {
    near_side(range, heading.opposite())
}

/// 橫向座標：南北向的路是 X、東西向是 Z
fn across_of(axis: RoadAxis, p: Vec2) -> f32 {
    match axis {
        RoadAxis::NorthSouth => p.x,
        RoadAxis::EastWest => p.y,
    }
}

/// 橫向差距最小的那一條
fn nearest(candidates: &[usize], sideways: impl Fn(usize) -> f32) -> Option<usize> {
    candidates
        .iter()
        .copied()
        .min_by(|&a, &b| sideways(a).abs().total_cmp(&sideways(b).abs()))
}

/// 路段接縫的連接線：接到另一段路上同方向、橫向最近的那一線
fn seam_links(drafts: &[Draft]) -> Vec<LaneLink> {
    let mut links = Vec::new();
    for (from, draft) in drafts.iter().enumerate().filter(|(_, d)| d.before_seam) {
        let forward = draft.strip.heading.outward();
        let start = draft.end();
        let beyond: Vec<usize> = (0..drafts.len())
            .filter(|&i| {
                let d = &drafts[i];
                d.strip.segment != draft.strip.segment
                    && d.strip.heading == draft.strip.heading
                    && near((d.start() - start).dot(forward), SEAM_TAPER)
            })
            .collect();
        let sideways = |i: usize| right_of(forward).dot(drafts[i].start() - start);
        if let Some(to) = nearest(&beyond, sideways) {
            links.push(LaneLink {
                from,
                to,
                turn: Turn::Straight,
                path: LanePath::shift(start, forward, drafts[to].start()),
                marked: true,
            });
        }
    }
    links
}

impl LaneNetwork {
    /// 由路網推出整張車道網
    pub fn new(layout: &MapLayout) -> Self {
        let junctions = junction_boxes(layout);
        let mut drafts = draft_strips(layout, &junctions);
        join_neighbours(&mut drafts);
        place_stops(layout, &mut drafts);
        let mut links = junction_links(&junctions, &drafts);
        links.extend(seam_links(&drafts));
        let mut network = Self {
            strips: drafts.into_iter().map(|d| d.strip).collect(),
            links,
            junctions: junctions.iter().map(|j| j.streets.clone()).collect(),
        };
        network.mark_open();
        network.turn_side_by_side(&junctions);
        network
    }

    /// 只有邊上那一線能轉的路口，讓其他線並排跟著轉：往旁邊數第幾線，就進旁邊第幾線，
    /// 不夠就都進最遠的那一線（匯入）。兩種車道要跟：
    /// 自己沒有任何連接線的（對面沒有路），和走得通、但自己的連接線都走不通的（直行只通到地圖邊界）
    fn turn_side_by_side(&mut self, junctions: &[JunctionBox]) {
        let mut added = Vec::new();
        for (i, strip) in self.strips.iter().enumerate() {
            let mut own = self.links.iter().filter(|l| l.from == i).peekable();
            let must_turn = own.peek().is_none();
            if !must_turn && (!strip.open || own.any(|l| self.strips[l.to].open)) {
                continue;
            }
            for (turn, step) in [
                (
                    Turn::Right,
                    (|s: &LaneStrip| s.right) as fn(&LaneStrip) -> _,
                ),
                (Turn::Left, |s: &LaneStrip| s.left),
                (Turn::Back, |s: &LaneStrip| s.left),
            ] {
                // 往轉彎那一側數到能轉的那一線
                let beside = std::iter::successors(step(strip), |&j| step(&self.strips[j]));
                let lead = beside.enumerate().find_map(|(n, j)| {
                    self.links
                        .iter()
                        .filter(|l| must_turn || self.strips[l.to].open)
                        .find(|l| l.from == j && l.turn == turn)
                        .map(|l| (n + 1, l))
                });
                if let Some((lanes, lead)) = lead {
                    added.extend(self.beside(junctions, i, lead, lanes, must_turn));
                }
            }
        }
        self.links.extend(added);
    }

    /// 和 lead 並排轉彎的連接線：從離它 lanes 線的車道段 from 出發，進離它 lanes 線的車道（不夠就進最遠的）
    fn beside(
        &self,
        junctions: &[JunctionBox],
        from: usize,
        lead: &LaneLink,
        lanes: usize,
        marked: bool,
    ) -> Option<LaneLink> {
        let strip = &self.strips[from];
        let junction = &junctions[strip.junction?];
        let away = |s: &LaneStrip| match lead.turn {
            Turn::Right => s.left,
            _ => s.right,
        };
        let to = std::iter::successors(Some(lead.to), |&j| away(&self.strips[j]))
            .take(lanes + 1)
            .last()?;
        let start = strip.path.at(strip.path.length());
        let end = self.strips[to].path.at(0.0);
        let path = if lead.turn == Turn::Back {
            let radius = junction.widest_u_turn(strip.heading);
            u_turn(start.pos, start.heading, end.pos, radius)
        } else {
            // 和 lead 的圓弧同一個圓心；接到同一線時，用離圓心近的那一邊
            let (at, _, radius) = lead.path.curves().next()?;
            let arc = lead.path.at(at);
            let center = arc.pos + right_of(arc.heading) * arc.curvature.signum() * radius;
            let to_center = |p: PathPoint| (center - p.pos).dot(right_of(p.heading)).abs();
            let radius = to_center(start).min(to_center(end));
            LanePath::turn(start.pos, start.heading, end.pos, end.heading, radius)
        };
        Some(LaneLink {
            from,
            to,
            turn: lead.turn,
            path,
            marked,
        })
    }

    /// 標出走得通的車道段：先當成都走得通，再把「自己和換得到的車道都接不到走得通的車道段」的
    /// 一輪一輪拿掉，直到沒有可拿的
    fn mark_open(&mut self) {
        for strip in &mut self.strips {
            strip.open = true;
        }
        loop {
            let dead: Vec<usize> = (0..self.strips.len())
                .filter(|&i| self.strips[i].open)
                .filter(|&i| {
                    !self
                        .links
                        .iter()
                        .any(|l| self.strips[l.to].open && self.abreast(i).any(|j| j == l.from))
                })
                .collect();
            if dead.is_empty() {
                break;
            }
            for i in dead {
                self.strips[i].open = false;
            }
        }
    }

    /// 第 i 條車道段，和從它一路換車道到得了的每一條
    pub fn abreast(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let left = std::iter::successors(self.strips[i].left, |&j| self.strips[j].left);
        let right = std::iter::successors(self.strips[i].right, |&j| self.strips[j].right);
        std::iter::once(i).chain(left).chain(right)
    }
}
