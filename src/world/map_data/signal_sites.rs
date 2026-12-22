//! 號誌點的幾何：每個「有車開進來的方向」的停止線與燈頭，每一組燈的全紅秒數，斑馬線與標線不畫的範圍。
//! 都由路網推算，不存。整個路網的標線（車道線加停止線）也在這裡組起來

use bevy::prelude::*;

use super::file::{OneWay, RoadAxis, RoadKind};
use super::geometry::{segment_reaches, JUNCTION_EPSILON};
use super::layout::{Junction, MapLayout};
use super::placement::Side;
use super::props::{lamppost_points, trash_can_points, vending_machine_points};
use super::section::Section;
use super::signals::{
    MidblockSignal, MIDBLOCK_HALF_SPAN, STOP_LINE_GAP, STOP_LINE_WIDTH, ZEBRA_DEPTH,
    ZEBRA_STRIPE_GAP, ZEBRA_STRIPE_WIDTH,
};
use super::surfaces::{
    lane_markings, Marking, MarkingColor, EDGE_LINE_INSET, YELLOW_LINE_OFFSET, YELLOW_LINE_WIDTH,
};

/// 路口的停止線上游邊（車頭該停的地方）離交會路路緣的距離：斑馬線、間隔、停止線
pub const STOP_LINE_SETBACK: f32 = ZEBRA_DEPTH + STOP_LINE_GAP + STOP_LINE_WIDTH;

/// 燈桿離車行道路緣的距離（在人行道上）
pub const HEAD_CURB_INSET: f32 = 0.5;

/// 燈桿過了交會路路緣（路段中間是斑馬線外緣）再往外的距離
pub const HEAD_BEYOND: f32 = 0.5;

/// 燈桿和其他路邊固定物的中心至少相隔這麼遠
pub const HEAD_FIXTURE_CLEARANCE: f32 = 1.0;

/// 全紅的清道速度：汽車的巡航速度
const CLEARANCE_SPEED: f32 = 14.0;

/// 全紅另外要清掉的車長
const CLEARANCE_CAR_LENGTH: f32 = 5.0;

/// 全紅進位到這個倍數
const ALL_RED_STEP: f32 = 0.5;

/// 全紅至少這麼久（設置規則：黃燈後至少 1 秒全紅）
const MIN_ALL_RED: f32 = 1.0;

/// 行人穿越號誌「行人」那一組之後的全紅
const PEDESTRIAN_ALL_RED: f32 = 1.0;

/// 比較燈桿與固定物距離時的浮點容差
const CLEARANCE_TOLERANCE: f32 = 1e-4;

/// 號誌點的種類
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalKind {
    /// 路口：南北、東西兩組
    Junction,
    /// 行人穿越號誌（車行道×徒步街）：車、行人兩組
    Crossing,
    /// 路段中間的行人穿越號誌：車、行人兩組
    Midblock,
}

/// 一個號誌點：一個控制器管它的兩組燈
#[derive(Debug, Clone, PartialEq)]
pub struct SignalSite {
    pub kind: SignalKind,
    /// 中心（x 是世界 X、y 是世界 Z）
    pub center: Vec2,
    /// 每一組黃燈之後的全紅秒數：路口是 [南北向, 東西向]，行人穿越是 [車, 行人]
    pub all_red: [f32; 2],
    /// 有車開進來的每一個方向
    pub approaches: Vec<Approach>,
    /// 斑馬線：路口與車行道×徒步街是每一邊有車行段的一條，路段中間是一條
    pub zebras: Vec<Zebra>,
    /// 標線不畫的範圍：每一條斑馬線從內緣到停止線上游邊（那一側沒有停止線時到斑馬線外緣）
    pub gaps: Vec<MarkingGap>,
}

/// 一條斑馬線：沿路深 `ZEBRA_DEPTH`，橫跨整個路寬（兩端被人行道、分隔島蓋住）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zebra {
    /// 畫在哪一個方向的路上
    pub axis: RoadAxis,
    /// 沿路範圍（由小到大）
    pub along: (f32, f32),
    /// 橫向範圍（由小到大）：那條路的整個路寬
    pub across: (f32, f32),
}

impl Zebra {
    /// 每條條紋的範圍：沿路是整條斑馬線的深度，橫向寬 `ZEBRA_STRIPE_WIDTH`、間隔 `ZEBRA_STRIPE_GAP`，
    /// 排得下幾條就幾條，以路中線對稱
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    pub fn stripes(&self) -> Vec<Rect> {
        let period = ZEBRA_STRIPE_WIDTH + ZEBRA_STRIPE_GAP;
        let count = ((self.across.1 - self.across.0) / period).floor() as usize;
        let middle = f32::midpoint(self.across.0, self.across.1);
        (0..count)
            .map(|i| {
                let centre = middle + (i as f32 - (count - 1) as f32 / 2.0) * period;
                let half = ZEBRA_STRIPE_WIDTH / 2.0;
                span_rect(self.axis, self.along, (centre - half, centre + half))
            })
            .collect()
    }
}

/// 標線不畫的一段：路（`axis`、中線 `road_at`）上，沿路範圍 `along`（由小到大）內的整個路寬
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarkingGap {
    pub axis: RoadAxis,
    pub road_at: f32,
    pub along: (f32, f32),
}

/// 一個有車開進來的方向
#[derive(Debug, Clone, PartialEq)]
pub struct Approach {
    /// 管它的那一組燈（`SignalSite::all_red` 的索引）
    pub group: usize,
    /// 行車方向
    pub heading: Side,
    /// 車開進來的那一段（`MapLayout::segments` 的索引）。停止線不一定在這一段的範圍裡：交會路的
    /// 人行道比 6.4 m 寬時，停止線在路口方塊裡（武昌街往西進中華路）；路段中間的號誌在路段接縫旁時，
    /// 停止線上游的車可能還在隔壁那一段（成都路 x 30.2：停止線在單行段，車從雙向段開過來）。
    /// 所以找「管著這台車的停止線」不能拿它篩車
    pub segment: usize,
    /// 停止線上游邊（車頭該停的地方）的沿路座標：南北向的路是 Z、東西向是 X
    pub stop_at: f32,
    /// 停止線橫跨的範圍（橫向座標，由小到大）：開進來那一側的每一塊車行道各一段
    pub stop_spans: Vec<(f32, f32)>,
    /// 燈桿的位置（x 是世界 X、y 是世界 Z）
    pub head: Vec2,
}

impl Approach {
    /// 停止線（x 是世界 X、y 是世界 Z）：沿路從上游邊 `stop_at` 往下游 `STOP_LINE_WIDTH`，
    /// `stop_spans` 的每一段一條
    pub fn stop_lines(&self) -> Vec<Rect> {
        let axis = axis_of(self.heading);
        let along = ordered(
            self.stop_at,
            self.stop_at + along_sign(self.heading) * STOP_LINE_WIDTH,
        );
        self.stop_spans
            .iter()
            .map(|&span| span_rect(axis, along, span))
            .collect()
    }

    /// 從 front（x 是世界 X、y 是世界 Z）沿行車方向到停止線上游邊的距離：還沒到是正的，開過了是負的
    pub fn distance_to_stop(&self, front: Vec2) -> f32 {
        let along = match axis_of(self.heading) {
            RoadAxis::NorthSouth => front.y,
            RoadAxis::EastWest => front.x,
        };
        (self.stop_at - along) * along_sign(self.heading)
    }

    /// p（x 是世界 X、y 是世界 Z）的橫向座標落在某一段停止線的範圍內，兩端各放寬 slack
    pub fn covers(&self, p: Vec2, slack: f32) -> bool {
        let across = match axis_of(self.heading) {
            RoadAxis::NorthSouth => p.x,
            RoadAxis::EastWest => p.y,
        };
        self.stop_spans
            .iter()
            .any(|&(from, to)| (from - slack..=to + slack).contains(&across))
    }
}

impl SignalSite {
    /// p（x 是世界 X、y 是世界 Z）的橫向座標落在 heading 那個軸向的路上：這個號誌點同一軸向每一個方向的
    /// 停止線範圍（兩端各放寬 slack），不分是哪一個方向的那一半。兩個方向都有來車時就是整條路的車行道；
    /// 雙向路只有一個方向開進來時只到那一半（西寧南路×漢口街的北段：南段是往南的單行道，沒有往北的線）
    pub fn road_covers(&self, heading: Side, p: Vec2, slack: f32) -> bool {
        let axis = axis_of(heading);
        self.approaches
            .iter()
            .filter(|a| axis_of(a.heading) == axis)
            .any(|a| a.covers(p, slack))
    }
}

/// 全紅秒數：車從停止線開到衝突範圍遠側（distance 公尺）再加一個車長，以清道速度要多久；
/// 進位到 0.5 秒，最少 1 秒
pub fn all_red_for(distance: f32) -> f32 {
    let seconds = (distance + CLEARANCE_CAR_LENGTH) / CLEARANCE_SPEED;
    ((seconds / ALL_RED_STEP).ceil() * ALL_RED_STEP).max(MIN_ALL_RED)
}

/// 燈桿從 head 沿 step（單位向量）往前移，直到和每一個固定物的中心都至少相隔 clearance
pub fn clear_of_fixtures(head: Vec2, step: Vec2, fixtures: &[Vec2], clearance: f32) -> Vec2 {
    let mut head = head;
    let touching_sq = (clearance - CLEARANCE_TOLERANCE).powi(2);
    // 每一輪往前越過一個碰到的固定物；越過的都在後面、只會越來越遠，所以每個最多越過一次
    for _ in 0..=fixtures.len() {
        let Some(fixture) = fixtures
            .iter()
            .find(|f| f.distance_squared(head) < touching_sq)
        else {
            break;
        };
        let offset = *fixture - head;
        let along = offset.dot(step);
        let across_sq = (offset - step * along).length_squared();
        head += step * (along + (clearance * clearance - across_sq).sqrt());
    }
    head
}

/// 燈頭沿路的位置，與碰到路邊固定物時往哪移（單位向量）
struct HeadSpot {
    along: f32,
    step: Vec2,
}

/// 往 heading 開時沿路座標變大是 +1、變小是 −1
fn along_sign(heading: Side) -> f32 {
    match heading {
        Side::South | Side::East => 1.0,
        Side::North | Side::West => -1.0,
    }
}

/// 往 heading 開的車走哪一個方向的路
fn axis_of(heading: Side) -> RoadAxis {
    match heading {
        Side::North | Side::South => RoadAxis::NorthSouth,
        Side::West | Side::East => RoadAxis::EastWest,
    }
}

/// 往 heading 開是沿路座標變大還是變小
fn flow_of(heading: Side) -> OneWay {
    if along_sign(heading) > 0.0 {
        OneWay::Increasing
    } else {
        OneWay::Decreasing
    }
}

/// 往 heading 開時右手邊在橫向座標大的那一側是 +1：往北的右手邊是東、往東的右手邊是南
fn right_sign(heading: Side) -> f32 {
    match heading {
        Side::North | Side::East => 1.0,
        Side::South | Side::West => -1.0,
    }
}

/// 沿路座標、橫向座標換成平面上的點（x 是世界 X、y 是世界 Z）
fn point(axis: RoadAxis, along: f32, across: f32) -> Vec2 {
    match axis {
        RoadAxis::NorthSouth => Vec2::new(across, along),
        RoadAxis::EastWest => Vec2::new(along, across),
    }
}

/// 兩個數由小到大
fn ordered(a: f32, b: f32) -> (f32, f32) {
    (a.min(b), a.max(b))
}

/// 沿路範圍 × 橫向範圍 → 世界的矩形（x 是世界 X、y 是世界 Z）
fn span_rect(axis: RoadAxis, along: (f32, f32), across: (f32, f32)) -> Rect {
    match axis {
        RoadAxis::NorthSouth => Rect::new(across.0, along.0, across.1, along.1),
        RoadAxis::EastWest => Rect::new(along.0, across.0, along.1, across.1),
    }
}

/// 燈頭碰到路邊固定物時往哪移（單位向量）：這條路過了號誌還有車行段時，燈頭在它的人行道上，
/// 沿行車方向移；沒有的話（T 字的支路、遠側是徒步街），燈頭在交會路遠側的人行道上，
/// 沿那條人行道往右手邊（離開路口）移
pub(super) fn fixture_step(heading: Side, road_goes_on: bool) -> Vec2 {
    if road_goes_on {
        heading.outward()
    } else {
        point(axis_of(heading), 0.0, right_sign(heading))
    }
}

/// 往 flow 方向的車道上的停止線：每一塊車行道一段，從邊線外緣到雙黃線外緣（單行整塊，兩側都是邊線外緣）
fn stop_spans(section: &Section, flow: OneWay) -> Vec<(f32, f32)> {
    let yellow_outer = YELLOW_LINE_OFFSET + YELLOW_LINE_WIDTH / 2.0;
    section
        .bands
        .iter()
        .filter_map(|band| {
            let lanes: Vec<_> = band
                .lanes(section.axis)
                .into_iter()
                .filter(|lane| lane.dir == flow)
                .collect();
            let (first, last) = (lanes.first()?, lanes.last()?);
            // 碰到這塊車行道的邊是邊線，否則是和對向車道之間的雙黃線
            let inset = |lane_edge: f32, band_edge: f32| {
                if (lane_edge - band_edge).abs() < JUNCTION_EPSILON {
                    EDGE_LINE_INSET
                } else {
                    yellow_outer
                }
            };
            Some((
                first.lo + inset(first.lo, band.lo),
                last.hi - inset(last.hi, band.hi),
            ))
        })
        .collect()
}

impl MapLayout {
    /// 整個路網的標線：車道線、雙黃線、邊線（號誌點的斑馬線到停止線之間整個路寬不畫），加上停止線。
    /// 不畫的範圍套到那條路上同一個方向、同一條中線的每一段：路段中間的號誌在路段接縫旁時也切得到
    pub fn lane_markings(&self) -> Vec<Marking> {
        let sites = self.signal_sites();
        let gaps: Vec<(usize, (f32, f32))> = sites
            .iter()
            .flat_map(|site| &site.gaps)
            .flat_map(|gap| {
                self.segments
                    .iter()
                    .enumerate()
                    .filter(|(_, seg)| {
                        seg.axis == gap.axis && (seg.at - gap.road_at).abs() < JUNCTION_EPSILON
                    })
                    .map(|(i, _)| (i, gap.along))
            })
            .collect();
        let mut markings = lane_markings(&self.segments, &self.sections, &self.crossings, &gaps);
        markings.extend(
            sites
                .iter()
                .flat_map(|site| &site.approaches)
                .flat_map(Approach::stop_lines)
                .map(|rect| Marking {
                    rect,
                    color: MarkingColor::White,
                }),
        );
        markings
    }

    /// 每一個號誌點（路口、行人穿越、路段中間，依序）的幾何
    pub fn signal_sites(&self) -> Vec<SignalSite> {
        let fixtures: Vec<Vec2> = [
            lamppost_points(self),
            trash_can_points(self),
            vending_machine_points(self),
        ]
        .into_iter()
        .flatten()
        .map(|p| p.pos)
        .collect();
        let junctions = self
            .signals
            .iter()
            .map(|j| self.junction_site(j, SignalKind::Junction, &Side::ALL, &fixtures));
        let crossings = self.crossing_signals.iter().map(|c| {
            let headings = match c.carriageway {
                RoadAxis::NorthSouth => [Side::North, Side::South],
                RoadAxis::EastWest => [Side::West, Side::East],
            };
            self.junction_site(&c.junction, SignalKind::Crossing, &headings, &fixtures)
        });
        let midblocks = self
            .midblock_signals
            .iter()
            .map(|m| self.midblock_site(m, &fixtures));
        junctions.chain(crossings).chain(midblocks).collect()
    }

    /// 路口與行人穿越號誌：每一個往 headings 開進來、有車行段的方向。路口停在交會路車行道外，
    /// 行人穿越停在徒步街口（它的立面線）外。斑馬線畫在 headings 來的那幾邊裡有車行段的每一邊
    /// （單行開出去的那一邊也畫），從交會路車行道的邊緣往外
    fn junction_site(
        &self,
        junction: &Junction,
        kind: SignalKind,
        headings: &[Side],
        fixtures: &[Vec2],
    ) -> SignalSite {
        let center = Vec2::new(junction.center.x, junction.center.z);
        let mut approaches = Vec::new();
        let mut clear = [Vec::new(), Vec::new()];
        let mut zebras = Vec::new();
        let mut gaps = Vec::new();
        for &heading in headings {
            let axis = axis_of(heading);
            let s = along_sign(heading);
            // 這條路的中線、交會路的中線與半寬
            let (road_at, road_half, cross_at, cross_half) = match axis {
                RoadAxis::NorthSouth => (
                    center.x,
                    junction.ns_width / 2.0,
                    center.y,
                    junction.ew_width / 2.0,
                ),
                RoadAxis::EastWest => (
                    center.y,
                    junction.ew_width / 2.0,
                    center.x,
                    junction.ns_width / 2.0,
                ),
            };
            // 來車那一側（往 heading 開進來的那一邊）的車行段：沒有的話這一邊不畫斑馬線、也沒有車開進來
            let arm: Vec<usize> = self
                .asphalt_arm(axis, road_at, cross_at, cross_half, -s)
                .collect();
            if arm.is_empty() {
                continue;
            }
            let cross = self.cross_carriageway(axis, cross_at, cross_half, road_at, road_half);
            let (near, far) = if s > 0.0 { cross } else { (cross.1, cross.0) };
            let zebra_outer = near - s * ZEBRA_DEPTH;
            zebras.push(Zebra {
                axis,
                along: ordered(near, zebra_outer),
                across: (road_at - road_half, road_at + road_half),
            });
            // 車開進來的那一段：單行的話方向要對；單行開出去的那一邊只有斑馬線
            let Some(segment) = arm.into_iter().find(|&i| {
                self.segments[i]
                    .oneway
                    .is_none_or(|dir| dir == flow_of(heading))
            }) else {
                gaps.push(MarkingGap {
                    axis,
                    road_at,
                    along: ordered(near, zebra_outer),
                });
                continue;
            };
            let stop_at = near - s * STOP_LINE_SETBACK;
            gaps.push(MarkingGap {
                axis,
                road_at,
                along: ordered(near, stop_at),
            });
            // 這條路過了路口還有沒有車行段：決定燈頭碰到固定物時往哪移
            let road_goes_on = self
                .asphalt_arm(axis, road_at, cross_at, cross_half, s)
                .next()
                .is_some();
            // 衝突範圍：路口是交會路的車行道，行人穿越清到遠側斑馬線的外緣
            let conflict_far = match kind {
                SignalKind::Junction => far,
                SignalKind::Crossing | SignalKind::Midblock => far + s * ZEBRA_DEPTH,
            };
            let group = match (kind, axis) {
                (SignalKind::Junction, RoadAxis::EastWest) => 1,
                _ => 0,
            };
            clear[group].push(all_red_for((conflict_far - stop_at) * s));
            let spot = HeadSpot {
                along: far + s * HEAD_BEYOND,
                step: fixture_step(heading, road_goes_on),
            };
            approaches.push(self.approach(heading, segment, stop_at, group, spot, fixtures));
        }
        let group_all_red = |g: usize| {
            clear[g]
                .iter()
                .copied()
                .reduce(f32::max)
                .unwrap_or(MIN_ALL_RED)
        };
        let all_red = match kind {
            SignalKind::Junction => [group_all_red(0), group_all_red(1)],
            SignalKind::Crossing | SignalKind::Midblock => [group_all_red(0), PEDESTRIAN_ALL_RED],
        };
        SignalSite {
            kind,
            center,
            all_red,
            approaches,
            zebras,
            gaps,
        }
    }

    /// 路段中間的行人穿越號誌：路段的每一個行車方向各一個
    fn midblock_site(&self, midblock: &MidblockSignal, fixtures: &[Vec2]) -> SignalSite {
        let seg = &self.segments[midblock.segment];
        let headings = match seg.axis {
            RoadAxis::NorthSouth => [Side::North, Side::South],
            RoadAxis::EastWest => [Side::West, Side::East],
        };
        let zebra = Zebra {
            axis: seg.axis,
            along: (
                midblock.at - ZEBRA_DEPTH / 2.0,
                midblock.at + ZEBRA_DEPTH / 2.0,
            ),
            across: (seg.at - seg.width / 2.0, seg.at + seg.width / 2.0),
        };
        // 標線不畫的範圍：斑馬線，再往有車開進來的那一側延到停止線上游邊
        let mut gap = zebra.along;
        let mut clear = Vec::new();
        let mut approaches = Vec::new();
        for heading in headings {
            if seg.oneway.is_some_and(|dir| dir != flow_of(heading)) {
                continue;
            }
            let s = along_sign(heading);
            let stop_at = midblock.at - s * MIDBLOCK_HALF_SPAN;
            gap = (gap.0.min(stop_at), gap.1.max(stop_at));
            // 清到遠側斑馬線的外緣
            clear.push(all_red_for(
                (midblock.at + s * ZEBRA_DEPTH / 2.0 - stop_at) * s,
            ));
            let spot = HeadSpot {
                along: midblock.at + s * (ZEBRA_DEPTH / 2.0 + HEAD_BEYOND),
                step: fixture_step(heading, true),
            };
            approaches.push(self.approach(heading, midblock.segment, stop_at, 0, spot, fixtures));
        }
        SignalSite {
            kind: SignalKind::Midblock,
            center: point(seg.axis, midblock.at, seg.at),
            all_red: [
                clear.into_iter().reduce(f32::max).unwrap_or(MIN_ALL_RED),
                PEDESTRIAN_ALL_RED,
            ],
            approaches,
            zebras: vec![zebra],
            gaps: vec![MarkingGap {
                axis: seg.axis,
                road_at: seg.at,
                along: gap,
            }],
        }
    }

    /// 一個開進來的方向：停止線橫跨開進來那一側的車道；燈桿在右手邊路緣外的人行道上，
    /// 沿路在 spot.along，碰到路邊固定物時沿 spot.step 移開
    fn approach(
        &self,
        heading: Side,
        segment: usize,
        stop_at: f32,
        group: usize,
        spot: HeadSpot,
        fixtures: &[Vec2],
    ) -> Approach {
        let section = &self.sections[segment];
        let seg = &self.segments[segment];
        let right = right_sign(heading);
        // SAFETY: 開進來的方向只取車行段，讀檔檢查保證車行段的斷面有車行道
        let (lo, hi) = section.carriageway_span().expect("車行段一定有車行道");
        let curb = if right > 0.0 { hi } else { lo };
        let head = point(seg.axis, spot.along, curb + right * HEAD_CURB_INSET);
        Approach {
            group,
            heading,
            segment,
            stop_at,
            stop_spans: stop_spans(section, flow_of(heading)),
            head: clear_of_fixtures(head, spot.step, fixtures, HEAD_FIXTURE_CLEARANCE),
        }
    }

    /// 這條路（axis、中線 road_at）接到交會路（中線 cross_at、半寬 cross_half）的車行段裡，
    /// 伸出交會路 toward 那一側（−1 沿路座標小的一側、+1 大的一側）立面線的那幾段
    fn asphalt_arm(
        &self,
        axis: RoadAxis,
        road_at: f32,
        cross_at: f32,
        cross_half: f32,
        toward: f32,
    ) -> impl Iterator<Item = usize> + '_ {
        let facade = cross_at + toward * cross_half;
        (0..self.segments.len()).filter(move |&i| {
            let seg = &self.segments[i];
            seg.axis == axis
                && (seg.at - road_at).abs() < JUNCTION_EPSILON
                && seg.kind == RoadKind::Asphalt
                && segment_reaches(seg.from, seg.to, cross_at, cross_half)
                && if toward < 0.0 {
                    seg.from < facade - JUNCTION_EPSILON
                } else {
                    seg.to > facade + JUNCTION_EPSILON
                }
        })
    }

    /// 交會路（中線 cross_at、半寬 cross_half）在這個路口的車行道範圍（路緣到路緣）：接到路口的路段
    /// 有車行道時取它的斷面；都是徒步段（斷面沒有車行道）時是兩側的立面線。axis 是開進來那條路的方向
    fn cross_carriageway(
        &self,
        axis: RoadAxis,
        cross_at: f32,
        cross_half: f32,
        road_at: f32,
        road_half: f32,
    ) -> (f32, f32) {
        self.segments
            .iter()
            .zip(&self.sections)
            .filter(|(seg, _)| {
                seg.axis != axis
                    && (seg.at - cross_at).abs() < JUNCTION_EPSILON
                    && segment_reaches(seg.from, seg.to, road_at, road_half)
            })
            .find_map(|(_, section)| section.carriageway_span())
            .unwrap_or((cross_at - cross_half, cross_at + cross_half))
    }
}
