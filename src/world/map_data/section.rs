//! 路的斷面：一段路橫著切開由哪幾條組成（人行道、車行道、分隔島、徒步鋪面），車行道有幾線、往哪走
//!
//! 斷面是自創的決定，放在 `ximending.ron`：每條有車行段的路一筆，同一條路的各段共用；
//! 各段的單行方向不同（`oneway`），所以車道的方向逐段推

use super::file::{BandSpec, OneWay, RoadAxis, RoadKind, RoadSegmentSpec, SectionSpec};
use super::layout::MapError;

/// 一般的路一線車道的參考寬度：車道數＝車行道寬 ÷ 這個值，四捨五入
pub const LANE_WIDTH_REFERENCE: f32 = 3.25;

/// 路緣石的寬度：算在人行道、分隔島的寬度裡
pub const CURB_WIDTH: f32 = 0.2;

/// 人行道至少要這麼寬（比路緣石寬，中間才有地方走）
const MIN_SIDEWALK: f32 = 1.0;

/// 分隔島至少要這麼寬：兩側的路緣石之間要留得下綠色的部分
const MIN_ISLAND: f32 = 0.5;

/// 單行的車行道至少要這麼寬（一線車道）
const MIN_ONE_WAY_CARRIAGEWAY: f32 = 3.0;

/// 雙向的車行道至少要這麼寬（每個方向一線）
const MIN_TWO_WAY_CARRIAGEWAY: f32 = 6.0;

/// 逐條給的車行道，每線車道的寬度範圍
const LANE_WIDTH_RANGE: (f32, f32) = (2.75, 4.0);

/// 逐條給的寬度加起來和路寬的容差
const BAND_SUM_TOLERANCE: f32 = 0.01;

/// 車行道上的車怎麼走
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// 整塊往同一個方向
    OneWay(OneWay),
    /// 雙向、中間沒有分隔：靠右行駛，南北向的路西半邊往南、東半邊往北，東西向的路南半邊往東、北半邊往西
    TwoWay,
}

/// 斷面上一條的種類
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandKind {
    Sidewalk,
    /// `lanes`：單行是整塊的車道數，雙向是每個方向的車道數
    Carriageway {
        lanes: u32,
        flow: Flow,
    },
    Island,
    /// 徒步街的鋪面（整條路寬）
    Paving,
}

/// 斷面上的一條：橫向的範圍 [lo, hi]（南北向的路是 X、東西向的路是 Z）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub lo: f32,
    pub hi: f32,
    pub kind: BandKind,
}

/// 一線車道：橫向的範圍與行車方向
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lane {
    pub lo: f32,
    pub hi: f32,
    pub dir: OneWay,
}

impl Lane {
    pub fn center(&self) -> f32 {
        f32::midpoint(self.lo, self.hi)
    }
}

/// 一段路的斷面：每一條由 lo 到 hi（西到東、北到南）排好、首尾相接，加起來是整個路寬
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub axis: RoadAxis,
    pub bands: Vec<Band>,
}

impl Band {
    /// 這一條的每一線車道，由 lo 到 hi；不是車行道時是空的。`axis` 決定雙向時哪半邊往哪走
    pub fn lanes(&self, axis: RoadAxis) -> Vec<Lane> {
        let BandKind::Carriageway { lanes: n, flow } = self.kind else {
            return Vec::new();
        };
        let halves = match flow {
            Flow::OneWay(dir) => vec![(self.lo, self.hi, dir)],
            Flow::TwoWay => {
                let mid = f32::midpoint(self.lo, self.hi);
                let lo_dir = lo_half_direction(axis);
                vec![(self.lo, mid, lo_dir), (mid, self.hi, opposite(lo_dir))]
            }
        };
        let mut lanes = Vec::new();
        for (lo, hi, dir) in halves {
            #[allow(clippy::cast_precision_loss)]
            let width = (hi - lo) / n as f32;
            for k in 0..n {
                #[allow(clippy::cast_precision_loss)]
                let start = lo + width * k as f32;
                lanes.push(Lane {
                    lo: start,
                    hi: start + width,
                    dir,
                });
            }
        }
        lanes
    }

    pub fn is_carriageway(&self) -> bool {
        matches!(self.kind, BandKind::Carriageway { .. })
    }
}

impl Section {
    /// 每一線車道，由 lo 到 hi
    pub fn lanes(&self) -> Vec<Lane> {
        self.bands
            .iter()
            .flat_map(|band| band.lanes(self.axis))
            .collect()
    }

    /// 從某一側的路緣數來第 |n| 線的中心：負的從 lo 側（西或北）數、正的從 hi 側（東或南）數。
    /// 只數得到和最外面那一線同方向的車道：單行的路是整條，雙向的路是那一個方向。數不到時回傳 None
    pub fn lane_center(&self, n: i32) -> Option<f32> {
        let mut lanes = self.lanes();
        if n > 0 {
            lanes.reverse();
        }
        let first = lanes.first()?.dir;
        let k = usize::try_from(n.unsigned_abs()).ok()?.checked_sub(1)?;
        lanes
            .iter()
            .take_while(|lane| lane.dir == first)
            .nth(k)
            .map(Lane::center)
    }

    /// 最外面兩塊車行道的外緣（lo 側, hi 側）；沒有車行道時是 None
    pub fn carriageway_span(&self) -> Option<(f32, f32)> {
        let mut carriageways = self.bands.iter().filter(|band| band.is_carriageway());
        let first = carriageways.next()?;
        let last = carriageways.next_back().unwrap_or(first);
        Some((first.lo, last.hi))
    }
}

/// 雙向、沒有分隔的車行道，lo 半邊的行車方向（靠右行駛）
fn lo_half_direction(axis: RoadAxis) -> OneWay {
    match axis {
        // 西半邊往南：沿路座標變大
        RoadAxis::NorthSouth => OneWay::Increasing,
        // 北半邊往西：沿路座標變小
        RoadAxis::EastWest => OneWay::Decreasing,
    }
}

fn opposite(dir: OneWay) -> OneWay {
    match dir {
        OneWay::Increasing => OneWay::Decreasing,
        OneWay::Decreasing => OneWay::Increasing,
    }
}

/// 一般的路照車行道寬推車道數：單行是整塊的，雙向是每個方向的；最少 1 線
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn lane_count(carriageway: f32, two_way: bool) -> u32 {
    let per_direction = if two_way {
        carriageway / 2.0
    } else {
        carriageway
    };
    ((per_direction / LANE_WIDTH_REFERENCE).round() as u32).max(1)
}

/// 一段路的斷面；`spec` 是這條路的斷面資料（徒步街沒有）。呼叫前要先通過 [`check_sections`]
pub fn resolve_section(seg: &RoadSegmentSpec, spec: Option<&SectionSpec>) -> Section {
    let lo = seg.at - seg.width / 2.0;
    let hi = seg.at + seg.width / 2.0;
    let band = |lo: f32, hi: f32, kind: BandKind| Band { lo, hi, kind };
    let bands = match (seg.kind, spec) {
        (RoadKind::Asphalt, Some(spec)) => match (&spec.sidewalk, &spec.bands) {
            (Some(sidewalk), _) => {
                let (inner_lo, inner_hi) = (lo + sidewalk, hi - sidewalk);
                let flow = seg.oneway.map_or(Flow::TwoWay, Flow::OneWay);
                let lanes = lane_count(inner_hi - inner_lo, flow == Flow::TwoWay);
                vec![
                    band(lo, inner_lo, BandKind::Sidewalk),
                    band(inner_lo, inner_hi, BandKind::Carriageway { lanes, flow }),
                    band(inner_hi, hi, BandKind::Sidewalk),
                ]
            }
            (None, Some(specs)) => listed_bands(seg, lo, specs),
            (None, None) => unreachable!("讀檔檢查擋掉了沒有寬度的斷面"),
        },
        _ => vec![band(lo, hi, BandKind::Paving)],
    };
    Section {
        axis: seg.axis,
        bands,
    }
}

/// 逐條給的斷面：由 lo 往 hi 排；雙向的路，每塊車行道的方向由它在路中線的哪一側推
fn listed_bands(seg: &RoadSegmentSpec, lo: f32, specs: &[BandSpec]) -> Vec<Band> {
    let mut start = lo;
    let mut bands: Vec<Band> = specs
        .iter()
        .map(|spec| {
            let (width, kind) = match *spec {
                BandSpec::Sidewalk(w) => (w, BandKind::Sidewalk),
                BandSpec::Island(w) => (w, BandKind::Island),
                BandSpec::Carriageway(w, lanes) => {
                    let dir = seg.oneway.unwrap_or_else(|| {
                        let lo_dir = lo_half_direction(seg.axis);
                        if start + w / 2.0 < seg.at {
                            lo_dir
                        } else {
                            opposite(lo_dir)
                        }
                    });
                    (
                        w,
                        BandKind::Carriageway {
                            lanes,
                            flow: Flow::OneWay(dir),
                        },
                    )
                }
            };
            let band = Band {
                lo: start,
                hi: start + width,
                kind,
            };
            start += width;
            band
        })
        .collect();
    // 加起來和路寬在容差內不同時，由最後一條吸收，讓它停在立面線上
    if let Some(last) = bands.last_mut() {
        last.hi = seg.at + seg.width / 2.0;
    }
    bands
}

/// 斷面資料：有車行段的路一筆、不能重複、不能寫沒有車行段的路；
/// 人行道寬與逐條給擇一，寬度要讓得下人行道、分隔島與車道
pub(super) fn check_sections(
    roads: &[RoadSegmentSpec],
    specs: &[SectionSpec],
    errors: &mut Vec<MapError>,
) {
    for (i, spec) in specs.iter().enumerate() {
        let tag = format!("斷面 #{i}（{}）", spec.street);
        if let Some(first) = specs[..i].iter().position(|s| s.street == spec.street) {
            errors.push(MapError(format!("{tag}：和 #{first} 是同一條路")));
            continue;
        }
        let segments: Vec<&RoadSegmentSpec> =
            roads.iter().filter(|s| s.street == spec.street).collect();
        if segments.is_empty() {
            errors.push(MapError(format!("{tag}：沒有這條路")));
            continue;
        }
        let asphalt: Vec<&RoadSegmentSpec> = segments
            .iter()
            .copied()
            .filter(|s| s.kind == RoadKind::Asphalt)
            .collect();
        if asphalt.is_empty() {
            errors.push(MapError(format!("{tag}：這條路沒有車行段，不用斷面")));
            continue;
        }
        match (&spec.sidewalk, &spec.bands) {
            (Some(sidewalk), None) => check_sidewalk_section(&tag, *sidewalk, &asphalt, errors),
            (None, Some(bands)) => check_listed_bands(&tag, bands, &asphalt, errors),
            _ => errors.push(MapError(format!(
                "{tag}：人行道寬（sidewalk）和逐條給（bands）要擇一"
            ))),
        }
    }
    let mut missing: Vec<&str> = Vec::new();
    for seg in roads.iter().filter(|s| s.kind == RoadKind::Asphalt) {
        if !specs.iter().any(|s| s.street == seg.street) && !missing.contains(&seg.street.as_str())
        {
            missing.push(&seg.street);
            errors.push(MapError(format!(
                "路「{}」有車行段，要有一筆斷面",
                seg.street
            )));
        }
    }
}

/// 只給人行道寬的斷面：人行道夠寬、每段車行道扣掉兩側人行道後夠寬
fn check_sidewalk_section(
    tag: &str,
    sidewalk: f32,
    asphalt: &[&RoadSegmentSpec],
    errors: &mut Vec<MapError>,
) {
    // 寫成「不是夠寬」：NaN 的比較都是 false，要落在報錯那一邊
    if !(sidewalk.is_finite() && sidewalk >= MIN_SIDEWALK) {
        errors.push(MapError(format!(
            "{tag}：人行道 {sidewalk} m，至少要 {MIN_SIDEWALK} m"
        )));
        return;
    }
    for seg in asphalt {
        let carriageway = seg.width - sidewalk * 2.0;
        let (min, flow) = if seg.oneway.is_some() {
            (MIN_ONE_WAY_CARRIAGEWAY, "單行")
        } else {
            (MIN_TWO_WAY_CARRIAGEWAY, "雙向")
        };
        if !(carriageway.is_finite() && carriageway >= min) {
            errors.push(MapError(format!(
                "{tag}：{flow}的路段（{}～{}）扣掉人行道後車行道只剩 {carriageway} m，至少要 {min} m",
                seg.from, seg.to
            )));
        }
    }
}

/// 逐條給的斷面：兩端是人行道，中間車行道與分隔島輪流、頭尾是車行道；每條寬度合理、
/// 加起來等於路寬；雙向的路段沒有跨過路中線的車行道
fn check_listed_bands(
    tag: &str,
    bands: &[BandSpec],
    asphalt: &[&RoadSegmentSpec],
    errors: &mut Vec<MapError>,
) {
    let is_sidewalk = |b: &BandSpec| matches!(b, BandSpec::Sidewalk(_));
    let is_carriageway = |b: &BandSpec| matches!(b, BandSpec::Carriageway(..));
    let ends_ok = bands.len() >= 3
        && bands.first().is_some_and(is_sidewalk)
        && bands.last().is_some_and(is_sidewalk);
    if !ends_ok {
        errors.push(MapError(format!("{tag}：兩端要是人行道")));
        return;
    }
    let inner = &bands[1..bands.len() - 1];
    // 第 0、2、4…條是車行道，第 1、3…條是分隔島，最後一條是車行道
    let alternates = inner.len() % 2 == 1
        && inner.iter().enumerate().all(|(k, b)| {
            if k % 2 == 0 {
                is_carriageway(b)
            } else {
                matches!(b, BandSpec::Island(_))
            }
        });
    if !alternates {
        errors.push(MapError(format!(
            "{tag}：兩側人行道之間要是車行道、分隔島輪流，頭尾是車行道"
        )));
        return;
    }
    let mut widths_ok = true;
    for (k, band) in bands.iter().enumerate() {
        let problem = match *band {
            BandSpec::Sidewalk(w) if !(w.is_finite() && w >= MIN_SIDEWALK) => {
                Some(format!("人行道 {w} m，至少要 {MIN_SIDEWALK} m"))
            }
            BandSpec::Island(w) if !(w.is_finite() && w >= MIN_ISLAND) => {
                Some(format!("分隔島 {w} m，至少要 {MIN_ISLAND} m"))
            }
            BandSpec::Carriageway(w, lanes) => carriageway_problem(w, lanes),
            _ => None,
        };
        if let Some(problem) = problem {
            widths_ok = false;
            errors.push(MapError(format!("{tag}：第 {k} 條{problem}")));
        }
    }
    if !widths_ok {
        return;
    }
    // 同名路段的位置與寬度一樣（`check_segments` 擋過、沒過就不會走到這裡），看第一段就夠
    let width = asphalt[0].width;
    let sum: f32 = bands.iter().map(band_width).sum();
    if (sum - width).abs() > BAND_SUM_TOLERANCE {
        errors.push(MapError(format!(
            "{tag}：每條加起來 {sum} m，和路寬 {width} m 不一樣"
        )));
        return;
    }
    let at = asphalt[0].at;
    let mut start = at - width / 2.0;
    for (k, band) in bands.iter().enumerate() {
        let end = start + band_width(band);
        let straddles = start < at - BAND_SUM_TOLERANCE && end > at + BAND_SUM_TOLERANCE;
        if is_carriageway(band) && straddles && asphalt.iter().any(|s| s.oneway.is_none()) {
            errors.push(MapError(format!(
                "{tag}：第 {k} 條車行道跨過路中線，雙向的路分不出往哪走"
            )));
        }
        start = end;
    }
}

/// 逐條給的一塊車行道：至少一線，每線的寬度在範圍內，整塊至少一線單行道寬
fn carriageway_problem(width: f32, lanes: u32) -> Option<String> {
    if !(width.is_finite() && width >= MIN_ONE_WAY_CARRIAGEWAY) {
        return Some(format!(
            "車行道 {width} m，至少要 {MIN_ONE_WAY_CARRIAGEWAY} m"
        ));
    }
    if lanes == 0 {
        return Some("車行道至少要一線".to_string());
    }
    #[allow(clippy::cast_precision_loss)]
    let lane = width / lanes as f32;
    let (min, max) = LANE_WIDTH_RANGE;
    if !(min..=max).contains(&lane) {
        return Some(format!(
            "車行道 {width} m 分 {lanes} 線，每線 {lane} m，要在 {min}～{max} m 之間"
        ));
    }
    None
}

fn band_width(band: &BandSpec) -> f32 {
    match *band {
        BandSpec::Sidewalk(w) | BandSpec::Island(w) | BandSpec::Carriageway(w, _) => w,
    }
}
