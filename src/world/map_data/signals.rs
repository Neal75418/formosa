//! 號誌點：路口號誌、行人穿越號誌（車行道×徒步街）、路段中間的行人穿越號誌，從資料檔解析並檢查

use super::file::{MidblockSignalSpec, OsmFile, RoadAxis, RoadKind};
use super::geometry::{segment_reaches, JUNCTION_EPSILON};
use super::layout::{Junction, MapError, MapLayout};

/// 斑馬線的深度（沿路方向）
pub const ZEBRA_DEPTH: f32 = 5.0;

/// 斑馬線每條條紋的寬度（橫向）
pub const ZEBRA_STRIPE_WIDTH: f32 = 0.5;

/// 斑馬線條紋之間的間隔（橫向）
pub const ZEBRA_STRIPE_GAP: f32 = 0.5;

/// 停止線離斑馬線外緣的距離
pub const STOP_LINE_GAP: f32 = 1.0;

/// 停止線的寬度（沿路方向）
pub const STOP_LINE_WIDTH: f32 = 0.4;

/// 路段中間的行人穿越號誌占的範圍：中心前後各這麼長（斑馬線加上兩側的停止線）
pub const MIDBLOCK_HALF_SPAN: f32 = ZEBRA_DEPTH / 2.0 + STOP_LINE_GAP + STOP_LINE_WIDTH;

/// 行人穿越號誌（車行道×徒步街，已通過讀檔檢查）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrossingSignal {
    pub junction: Junction,
    /// 有車行道的那條路是南北向還是東西向（另一條在這個路口兩側都是徒步街）
    pub carriageway: RoadAxis,
}

/// 路段中間的行人穿越號誌（已通過讀檔檢查）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MidblockSignal {
    /// 所在的路段（`MapLayout::segments` 的索引）
    pub segment: usize,
    /// 沿路座標（南北向是 Z、東西向是 X）：斑馬線的中心
    pub at: f32,
}

impl MapLayout {
    /// 解析三類號誌點；每一筆錯誤記進 errors（訊息指出是哪一類的第幾筆）
    pub(super) fn resolve_signals(&mut self, osm: &OsmFile, errors: &mut Vec<MapError>) {
        let signals = self.resolve_junctions("號誌", &osm.signal_junctions, errors);
        let crossings = self.resolve_junctions("行人穿越號誌", &osm.crossing_signals, errors);
        self.crossing_signals = crossings
            .into_iter()
            .filter_map(|(i, junction)| {
                let (a, b) = &osm.crossing_signals[i];
                let checked = match signals.iter().find(|(_, s)| s.center == junction.center) {
                    Some((k, _)) => Err(format!("和號誌 #{k} 是同一個路口")),
                    None => self.check_crossing(a, b),
                };
                checked
                    .map_err(|reason| {
                        errors.push(MapError(format!("行人穿越號誌 #{i}（{a}×{b}）：{reason}")));
                    })
                    .ok()
                    .map(|carriageway| CrossingSignal {
                        junction,
                        carriageway,
                    })
            })
            .collect();
        self.signals = signals.into_iter().map(|(_, j)| j).collect();
        self.midblock_signals = self.resolve_midblocks(&osm.midblock_signals, errors);
    }

    /// 一串「兩條路名」解析成路口（附上在資料檔裡的序號）；解析不了或重複的記成錯誤
    /// （例如「號誌 #2（中華路×成都路）：…」）
    fn resolve_junctions(
        &self,
        kind: &str,
        pairs: &[(String, String)],
        errors: &mut Vec<MapError>,
    ) -> Vec<(usize, Junction)> {
        let mut junctions: Vec<(usize, Junction)> = Vec::new();
        for (i, (a, b)) in pairs.iter().enumerate() {
            match self.junction(a, b) {
                Ok(j) => match junctions.iter().find(|(_, seen)| seen.center == j.center) {
                    Some((first, _)) => errors.push(MapError(format!(
                        "{kind} #{i}（{a}×{b}）：和 #{first} 是同一個路口"
                    ))),
                    None => junctions.push((i, j)),
                },
                Err(reason) => errors.push(MapError(format!("{kind} #{i}（{a}×{b}）：{reason}"))),
            }
        }
        junctions
    }

    /// 行人穿越號誌的路口：一條路在這個路口兩側都是徒步街（兩側都有路、搆得到路口的每一段都是徒步街），
    /// 另一條路有車行段接到這個路口。回傳有車行段的那條路的方向
    fn check_crossing(&self, a: &str, b: &str) -> Result<RoadAxis, String> {
        let (junction, [(ns, ns_segments), (ew, ew_segments)]) = self.junction_reach(a, b)?;
        let arms = junction.arms;
        let kind = |i: &usize| self.segments[*i].kind;
        let pedestrian = |segments: &[usize], both_sides: bool| {
            both_sides && segments.iter().all(|i| kind(i) == RoadKind::Pedestrian)
        };
        let (street, carriageway) = match (
            pedestrian(&ns_segments, arms[0] && arms[1]),
            pedestrian(&ew_segments, arms[2] && arms[3]),
        ) {
            (true, _) => (ew, ew_segments),
            (false, true) => (ns, ns_segments),
            (false, false) => return Err("沒有一條路在這個路口兩側都是徒步街".to_string()),
        };
        if carriageway.iter().any(|i| kind(i) == RoadKind::Asphalt) {
            Ok(street.axis)
        } else {
            Err(format!("「{}」在這個路口沒有車行段", street.name))
        }
    }

    /// 解析路段中間的行人穿越號誌；不合規則的記成錯誤
    fn resolve_midblocks(
        &self,
        specs: &[MidblockSignalSpec],
        errors: &mut Vec<MapError>,
    ) -> Vec<MidblockSignal> {
        let mut found: Vec<(usize, MidblockSignal)> = Vec::new();
        for (i, spec) in specs.iter().enumerate() {
            let checked = self.midblock(spec).and_then(|m| {
                let street = &self.segments[m.segment].street;
                match found.iter().find(|(_, seen)| {
                    self.segments[seen.segment].street == *street
                        && (seen.at - m.at).abs() < 2.0 * MIDBLOCK_HALF_SPAN - JUNCTION_EPSILON
                }) {
                    Some((first, _)) => Err(format!("和 #{first} 重疊")),
                    None => Ok(m),
                }
            });
            match checked {
                Ok(m) => found.push((i, m)),
                Err(reason) => errors.push(MapError(format!(
                    "路段中間號誌 #{i}（{} {}）：{reason}",
                    spec.street, spec.at
                ))),
            }
        }
        found.into_iter().map(|(_, m)| m).collect()
    }

    /// 一個路段中間的行人穿越號誌：斑馬線與兩側停止線要整段落在同一段車行路段裡，不碰到任何路口方塊
    fn midblock(&self, spec: &MidblockSignalSpec) -> Result<MidblockSignal, String> {
        let street = self
            .find_street(&spec.street)
            .ok_or_else(|| format!("沒有「{}」這條路", spec.street))?;
        let (lo, hi) = (spec.at - MIDBLOCK_HALF_SPAN, spec.at + MIDBLOCK_HALF_SPAN);
        let span = format!("斑馬線與兩側停止線（{lo:.1}～{hi:.1}）");
        let segment = self
            .segments
            .iter()
            .position(|s| {
                s.street == spec.street
                    && s.kind == RoadKind::Asphalt
                    && lo >= s.from - JUNCTION_EPSILON
                    && hi <= s.to + JUNCTION_EPSILON
            })
            .ok_or_else(|| format!("{span}沒有整段落在同一段車行路段裡"))?;
        // 路口方塊：接到這條路的每一段交會路（徒步街也算），沿這條路占交會路的整個路寬
        let junction = self.segments.iter().find(|other| {
            let half = other.width / 2.0;
            other.axis != street.axis
                && segment_reaches(other.from, other.to, street.at, street.width / 2.0)
                && lo < other.at + half + JUNCTION_EPSILON
                && hi > other.at - half - JUNCTION_EPSILON
        });
        match junction {
            Some(other) => Err(format!("{span}碰到「{}」的路口", other.street)),
            None => Ok(MidblockSignal {
                segment,
                at: spec.at,
            }),
        }
    }
}
