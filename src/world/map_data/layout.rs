//! 檢查並解析地圖資料檔，產生系統直接取用的 `MapLayout`

use bevy::prelude::*;

use super::blocks::{
    fill_frontages, fill_plaza_frontages, forecourt, kept_clear_around, place_anchors, Lot,
};
use super::checks::{
    check_bounds_and_spawn, check_footprints, check_outlines, check_plazas, check_segments,
};
use super::file::{
    FootprintSpec, LandmarkSpec, MapFile, OsmFile, PlazaSpec, RoadAxis, RoadKind, RoadSegmentSpec,
};
use super::geometry::{
    clip_to_roads, grid_for, ground_for, rects_overlap, segment_reaches, segment_rect, walls_for,
    GridSpec, WallBox, FLEE_INSET, JUNCTION_EPSILON, MIN_BUILDING_SIDE,
};
use super::lanes::LaneNetwork;
use super::placement::{street_side, FrontRoad, Side};
use super::plazas::{
    clip_plaza, disjoint, fill_gaps, outside_of, plaza_frontage_lines, PlazaPiece, MAX_FILL_ROUNDS,
};
use super::routes::NpcRoute;
use super::section::{check_sections, resolve_section, BandKind, Section};
use super::signals::{CrossingSignal, MidblockSignal};
use super::surfaces::{find_crossings, road_surfaces, Crossing, Surface};
use crate::world::{MapBounds, FLOOR_HEIGHT};

/// 資料檔的一筆錯誤（訊息指出是哪一筆）
#[derive(Debug, Clone, PartialEq)]
pub struct MapError(pub String);

impl std::fmt::Display for MapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// 一條路（同名路段合併）：方向、中線位置、寬度
#[derive(Debug, Clone, PartialEq)]
pub struct Street {
    pub name: String,
    pub axis: RoadAxis,
    pub at: f32,
    pub width: f32,
}

/// 路口：中心（南北向路的 X、東西向路的 Z）與兩條路的寬度
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Junction {
    pub center: Vec3,
    pub ns_width: f32,
    pub ew_width: f32,
    /// 北、南、西、東：那一側真的有路伸出交會路的路緣（T 字路口有一側是 false）
    pub arms: [bool; 4],
}

/// 路口，與南北向、東西向的路各自搆得到它的路段（`MapLayout::segments` 的索引）
pub(super) type JunctionReach<'a> = (Junction, [(&'a Street, Vec<usize>); 2]);

/// 一個建築輪廓（已通過讀檔檢查）：x 是世界 X、y 是世界 Z
#[derive(Debug, Clone, PartialEq)]
pub struct BuildingOutline {
    pub id: String,
    pub rect: Rect,
    pub levels: Option<u32>,
}

/// 擺好位置的建築：中心與 (寬, 高, 深)；寬沿 X、深沿 Z
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedBuilding {
    pub name: String,
    pub pos: Vec3,
    pub size: Vec3,
    /// 正面朝哪一面
    pub facing: Side,
    /// 一般建築正面臨著的路（臨廣場、不臨街是 `None`）；地標不記，是 `None`
    pub front_road: Option<FrontRoad>,
}

/// 解析後的地圖：路名都已換成座標，系統只負責生成
#[derive(Resource, Debug, Clone)]
pub struct MapLayout {
    pub bounds: MapBounds,
    /// 玩家出生點 (x, z)
    pub spawn: Vec2,
    pub ground_center: Vec3,
    pub ground_collider_half_extents: Vec3,
    /// 東、西、南、北
    pub walls: [WallBox; 4],
    /// 路網的每一段，順序同資料檔
    pub segments: Vec<RoadSegmentSpec>,
    /// 每一段路的斷面，順序同 `segments`
    pub sections: Vec<Section>,
    /// 交會的每一對路段與誰是主路
    pub crossings: Vec<Crossing>,
    /// 同名路段合併成的路，順序依第一次出現
    streets: Vec<Street>,
    /// 行人 A* 網格的範圍
    pub grid: GridSpec,
    /// 有號誌的路口（斑馬線也畫在這些路口）
    pub signals: Vec<Junction>,
    /// 行人穿越號誌（車行道×徒步街）
    pub crossing_signals: Vec<CrossingSignal>,
    /// 路段中間的行人穿越號誌
    pub midblock_signals: Vec<MidblockSignal>,
    /// 車道網
    pub lanes: LaneNetwork,
    /// NPC 車路線
    pub routes: Vec<NpcRoute>,
    /// 地標：有名字、各有造型的那幾棟
    pub buildings: Vec<PlacedBuilding>,
    /// 一般建築：錨點（有輪廓的）在前，沿街補滿的街屋在後；名稱是建地的編號
    pub street_buildings: Vec<PlacedBuilding>,
    /// 資料檔裡每一個建築輪廓，順序同資料檔
    pub outlines: Vec<BuildingOutline>,
    /// 資料檔裡每一個輪廓裁掉壓到路的部分後的範圍（名稱, 矩形）：蓋成建築的、留作公園的都在
    footprints: Vec<(String, Rect)>,
    /// 徒步廣場：互不重疊的矩形，不壓路也不壓建築
    pub plazas: Vec<PlazaPiece>,
}

impl MapLayout {
    /// 檢查並解析，分兩階段：先檢查不需要查路名的部分（邊界、出生點、路段、輪廓），
    /// 都通過才解析路名（號誌路口、NPC 路線）與地標；每一階段回傳該階段的每一筆錯誤
    pub fn from_files(osm: &OsmFile, own: &MapFile) -> Result<Self, Vec<MapError>> {
        let mut errors = Vec::new();
        let bounds_ok = check_bounds_and_spawn(osm, own, &mut errors);
        let before_segments = errors.len();
        check_segments(osm, bounds_ok, &mut errors);
        // 路段本身有錯（例如同名路段寬度不一致）時，斷面的寬度檢查會連帶誤報
        if errors.len() == before_segments {
            check_sections(&osm.roads, &own.sections, &mut errors);
        }
        check_footprints(osm, &mut errors);
        check_outlines(osm, bounds_ok, &mut errors);
        check_plazas(osm, bounds_ok, &mut errors);
        if !errors.is_empty() {
            return Err(errors);
        }
        let mut layout = Self::base(osm, own);
        match find_crossings(&layout.segments) {
            Ok(crossings) => layout.crossings = crossings,
            Err(reasons) => errors.extend(reasons.into_iter().map(MapError)),
        }
        layout.resolve_signals(osm, &mut errors);
        // 車道網由交會與號誌推出來，那兩樣有錯時先不看路線
        if errors.is_empty() {
            layout.lanes = LaneNetwork::new(&layout);
            layout.routes = layout.resolve_routes(&own.npc_routes, &mut errors);
        }
        layout.buildings = layout.resolve_landmarks(&osm.landmarks, &own.landmarks, &mut errors);
        if !errors.is_empty() {
            return Err(errors);
        }
        (layout.street_buildings, layout.plazas) = layout.place_street_buildings(&osm.plazas);
        Ok(layout)
    }

    /// 不需要查路名的部分：地面、邊界牆、A* 網格都由邊界推算
    fn base(osm: &OsmFile, own: &MapFile) -> Self {
        let b = osm.bounds;
        let bounds = MapBounds {
            min_x: b.min_x,
            max_x: b.max_x,
            min_z: b.min_z,
            max_z: b.max_z,
        };
        let (ground_center, ground_collider_half_extents) = ground_for(&bounds);
        Self {
            walls: walls_for(&bounds),
            grid: grid_for(&bounds),
            bounds,
            spawn: Vec2::new(own.spawn.0, own.spawn.1),
            ground_center,
            ground_collider_half_extents,
            segments: osm.roads.clone(),
            sections: osm
                .roads
                .iter()
                .map(|seg| {
                    resolve_section(seg, own.sections.iter().find(|s| s.street == seg.street))
                })
                .collect(),
            streets: build_streets(&osm.roads),
            crossings: Vec::new(),
            signals: Vec::new(),
            crossing_signals: Vec::new(),
            midblock_signals: Vec::new(),
            lanes: LaneNetwork::default(),
            routes: Vec::new(),
            buildings: Vec::new(),
            street_buildings: Vec::new(),
            outlines: osm
                .buildings
                .iter()
                .map(|o| BuildingOutline {
                    id: o.id.clone(),
                    rect: Rect::new(o.rect.min_x, o.rect.min_z, o.rect.max_x, o.rect.max_z),
                    levels: o.levels,
                })
                .collect(),
            footprints: osm
                .landmarks
                .iter()
                .map(|f| {
                    let r = f.rect;
                    let rect = Rect::new(r.min_x, r.min_z, r.max_x, r.max_z);
                    (f.name.clone(), clip_to_roads(rect, &osm.roads))
                })
                .collect(),
            plazas: Vec::new(),
        }
    }

    /// 整個路網的路面：互不重疊，加起來剛好蓋滿每段路的範圍
    pub fn road_surfaces(&self) -> Vec<Surface> {
        road_surfaces(&self.segments, &self.sections, &self.crossings)
    }

    /// 所有的路
    pub fn streets(&self) -> &[Street] {
        &self.streets
    }

    /// 依路名取路（名稱寫在程式裡，打錯字時在這裡 panic）
    pub fn street(&self, name: &str) -> &Street {
        self.find_street(name)
            .unwrap_or_else(|| panic!("地圖沒有「{name}」這條路"))
    }

    pub(super) fn find_street(&self, name: &str) -> Option<&Street> {
        self.streets.iter().find(|s| s.name == name)
    }

    /// 行人越界即移除的範圍：地圖邊界（x 是世界 X、y 是世界 Z）
    pub fn pedestrian_area(&self) -> Rect {
        let b = &self.bounds;
        Rect::new(b.min_x, b.min_z, b.max_x, b.max_z)
    }

    /// 行人逃跑目標的範圍：越界線再內縮 FLEE_INSET，逃跑目標離越界線留這段緩衝（恐慌逃跑不經過這裡）
    pub fn flee_area(&self) -> Rect {
        self.pedestrian_area().inflate(-FLEE_INSET)
    }

    /// 東西向的路北側（−Z）人行道的中線 Z（名稱寫在程式裡，打錯字或不是有人行道的路時在這裡 panic）
    pub fn north_sidewalk_z(&self, name: &str) -> f32 {
        let i = self
            .segments
            .iter()
            .position(|s| s.street == name && s.kind == RoadKind::Asphalt)
            .unwrap_or_else(|| panic!("地圖沒有「{name}」這條有車行段的路"));
        let north = self.sections[i].bands[0];
        assert!(
            self.segments[i].axis == RoadAxis::EastWest && north.kind == BandKind::Sidewalk,
            "「{name}」不是東西向、有人行道的路"
        );
        f32::midpoint(north.lo, north.hi)
    }

    /// 路的中線位置（南北向是 X、東西向是 Z）
    pub fn at(&self, name: &str) -> f32 {
        self.street(name).at
    }

    /// 兩條路（一南北、一東西，順序不拘）的路口。交點要落在雙方各自某一段的範圍內，
    /// 或離段端不超過另一條路的半寬
    pub fn junction(&self, a: &str, b: &str) -> Result<Junction, String> {
        self.junction_reach(a, b).map(|(junction, _)| junction)
    }

    /// 同 `junction`，另外回傳南北向、東西向的路，和它們各自搆得到這個路口的路段
    pub(super) fn junction_reach(&self, a: &str, b: &str) -> Result<JunctionReach<'_>, String> {
        let first = self
            .find_street(a)
            .ok_or_else(|| format!("沒有「{a}」這條路"))?;
        let second = self
            .find_street(b)
            .ok_or_else(|| format!("沒有「{b}」這條路"))?;
        let (ns, ew) = match (first.axis, second.axis) {
            (RoadAxis::NorthSouth, RoadAxis::EastWest) => (first, second),
            (RoadAxis::EastWest, RoadAxis::NorthSouth) => (second, first),
            _ => return Err(format!("「{a}」和「{b}」不是一南北、一東西")),
        };
        // 只看搆得到這個路口的路段：同名路在別處的另一段不算
        let reaching = |street: &Street, cross: &Street| -> Vec<usize> {
            (0..self.segments.len())
                .filter(|&i| {
                    let s = &self.segments[i];
                    s.street == street.name
                        && segment_reaches(s.from, s.to, cross.at, cross.width / 2.0)
                })
                .collect()
        };
        let (ns_segments, ew_segments) = (reaching(ns, ew), reaching(ew, ns));
        if !ns_segments.is_empty() && !ew_segments.is_empty() {
            // 那一側有路：某一段伸出交會路的路緣超過浮點容差
            let reaches_past = |segments: &[usize], edge: f32, before: bool| {
                segments.iter().any(|&i| {
                    let s = &self.segments[i];
                    if before {
                        s.from < edge - JUNCTION_EPSILON
                    } else {
                        s.to > edge + JUNCTION_EPSILON
                    }
                })
            };
            let arms = [
                reaches_past(&ns_segments, ew.at - ew.width / 2.0, true),
                reaches_past(&ns_segments, ew.at + ew.width / 2.0, false),
                reaches_past(&ew_segments, ns.at - ns.width / 2.0, true),
                reaches_past(&ew_segments, ns.at + ns.width / 2.0, false),
            ];
            let junction = Junction {
                center: Vec3::new(ns.at, 0.0, ew.at),
                ns_width: ns.width,
                ew_width: ew.width,
                arms,
            };
            Ok((junction, [(ns, ns_segments), (ew, ew_segments)]))
        } else {
            Err(format!("「{}」和「{}」沒有交會", ns.name, ew.name))
        }
    }

    /// 一般建築與徒步廣場。優先順序：路＞地標＞廣場＞錨點＞街屋。
    /// 1. 廣場：OpenStreetMap 的矩形裁掉路與地標、退縮地標的前庭，第一次補縫，互不重疊
    /// 2. 建築：地標與公園的輪廓、每棟地標的後巷與前庭、廣場先保留，夠大的建築輪廓擺成錨點，
    ///    其餘的臨街面用街屋補滿，最後沿廣場的邊排街屋
    /// 3. 第二次補縫：建築排完才看得到的縫（錨點縮成整開間、街屋的面寬和斜段的階對不齊）；只加鋪面，不回頭改建築。
    ///    補縫扣掉已經有的廣場，不會和它們重疊，不用再做一次互不重疊
    fn place_street_buildings(
        &self,
        specs: &[PlazaSpec],
    ) -> (Vec<PlacedBuilding>, Vec<PlazaPiece>) {
        let footprints: Vec<Rect> = self.footprints.iter().map(|(_, rect)| *rect).collect();
        let bounds = self.pedestrian_area();
        let obstacles: Vec<Rect> = self
            .segments
            .iter()
            .map(segment_rect)
            .chain(footprints.iter().copied())
            .collect();
        let mut pieces = self.plaza_pieces(specs, &obstacles);
        let mut partners: Vec<Rect> = obstacles
            .iter()
            .copied()
            .chain(outside_of(bounds))
            .collect();
        let rounds = fill_gaps(&mut pieces, &partners, 1);
        debug_assert!(rounds < MAX_FILL_ROUNDS, "第一次補縫做滿 {rounds} 輪還沒停");
        let pieces = disjoint(pieces);

        let mut taken: Vec<Rect> = footprints;
        taken.extend(
            self.buildings.iter().map(|landmark| {
                kept_clear_around(landmark.rect(), landmark.facing, &self.segments)
            }),
        );
        let anchors = place_anchors(&self.outlines, &self.segments, &taken, &pieces);
        taken.extend(pieces.iter().map(|piece| piece.rect));
        taken.extend(anchors.iter().map(|lot| lot.rect));
        let houses = fill_frontages(&self.segments, bounds, &taken);
        taken.extend(houses.iter().map(|lot| lot.rect));
        let lines = plaza_frontage_lines(&pieces, &partners);
        let plaza_houses = fill_plaza_frontages(&lines, &self.segments, bounds, &taken);
        let lots: Vec<Lot> = anchors
            .into_iter()
            .chain(houses)
            .chain(plaza_houses)
            .collect();

        partners.extend(lots.iter().map(|lot| lot.rect));
        let mut plazas = pieces;
        let rounds = fill_gaps(&mut plazas, &partners, 2);
        debug_assert!(rounds < MAX_FILL_ROUNDS, "第二次補縫做滿 {rounds} 輪還沒停");
        let buildings = lots
            .into_iter()
            .map(|lot| {
                #[allow(clippy::cast_precision_loss)]
                let height = lot.floors as f32 * FLOOR_HEIGHT;
                let center = lot.rect.center();
                PlacedBuilding {
                    name: lot.id,
                    pos: Vec3::new(center.x, height / 2.0, center.y),
                    size: Vec3::new(lot.rect.width(), height, lot.rect.height()),
                    facing: lot.facing,
                    front_road: lot.front_road,
                }
            })
            .collect();
        (buildings, plazas)
    }

    /// 廣場的第 1、2 點：OpenStreetMap 的每個矩形扣掉 obstacles（路段、地標與公園的輪廓），
    /// 加上退縮地標的前庭（裁完比 1 m 窄的不算）。rank 照資料檔順序，前庭排在後面
    fn plaza_pieces(&self, specs: &[PlazaSpec], obstacles: &[Rect]) -> Vec<PlazaPiece> {
        let mut pieces = Vec::new();
        for (rank, spec) in specs.iter().enumerate() {
            for r in &spec.rects {
                let rect = Rect::new(r.min_x, r.min_z, r.max_x, r.max_z);
                pieces.extend(
                    clip_plaza(rect, obstacles)
                        .into_iter()
                        .map(|part| PlazaPiece {
                            owner: spec.id.clone(),
                            rank,
                            osm: true,
                            fill: 0,
                            rect: part,
                        }),
                );
            }
        }
        for (k, landmark) in self.buildings.iter().enumerate() {
            let court = forecourt(landmark.rect(), landmark.facing, &self.segments);
            for part in clip_plaza(court, obstacles) {
                pieces.push(PlazaPiece {
                    owner: format!("{}前庭", landmark.name),
                    rank: specs.len() + k,
                    osm: false,
                    fill: 0,
                    rect: part,
                });
            }
        }
        pieces
    }

    /// 所有實心的建築：地標與一般建築
    pub fn solid_buildings(&self) -> impl Iterator<Item = &PlacedBuilding> {
        self.buildings.iter().chain(&self.street_buildings)
    }

    /// 依名稱取輪廓的範圍，已裁掉壓到路的部分（名稱寫在程式裡，打錯字時在這裡 panic）
    pub fn footprint(&self, name: &str) -> Rect {
        self.footprints
            .iter()
            .find(|(n, _)| n == name)
            .map_or_else(|| panic!("地圖沒有「{name}」這個輪廓"), |(_, rect)| *rect)
    }

    /// 依名稱取建築（名稱寫在程式裡，打錯字時在這裡 panic）
    pub fn building(&self, name: &str) -> &PlacedBuilding {
        self.buildings
            .iter()
            .find(|b| b.name == name)
            .unwrap_or_else(|| panic!("地圖沒有「{name}」這棟建築"))
    }

    /// 地標：輪廓裁掉壓到路的部分後蓋成一棟；找不到輪廓、樓層給法不對、裁完太小、
    /// 超出邊界、和前面的地標同名或重疊，都記成錯誤（建築不會無聲無息地消失）
    fn resolve_landmarks(
        &self,
        footprints: &[FootprintSpec],
        specs: &[LandmarkSpec],
        errors: &mut Vec<MapError>,
    ) -> Vec<PlacedBuilding> {
        let mut placed: Vec<(usize, Rect, PlacedBuilding)> = Vec::new();
        for (i, spec) in specs.iter().enumerate() {
            let tag = format!("地標 #{i}（{}）", spec.name);
            match self.place_landmark(footprints, spec) {
                Ok((rect, building)) => {
                    let clash = placed.iter().find_map(|(j, other_rect, other)| {
                        if other.name == building.name {
                            Some(format!("和 #{j} 同名"))
                        } else if rects_overlap(rect, *other_rect) {
                            Some(format!("和 #{j}（{}）重疊", other.name))
                        } else {
                            None
                        }
                    });
                    match clash {
                        Some(reason) => errors.push(MapError(format!("{tag}：{reason}"))),
                        None => placed.push((i, rect, building)),
                    }
                }
                Err(reason) => errors.push(MapError(format!("{tag}：{reason}"))),
            }
        }
        placed.into_iter().map(|(_, _, b)| b).collect()
    }

    fn place_landmark(
        &self,
        footprints: &[FootprintSpec],
        spec: &LandmarkSpec,
    ) -> Result<(Rect, PlacedBuilding), String> {
        let footprint = footprints
            .iter()
            .find(|f| f.name == spec.footprint)
            .ok_or_else(|| format!("沒有「{}」這個輪廓", spec.footprint))?;
        let floors = match (footprint.levels, spec.floors) {
            (Some(levels), None) => levels,
            (None, Some(floors)) => floors,
            (Some(levels), Some(_)) => {
                return Err(format!("輪廓已經標了 {levels} 層，不能再給 floors"))
            }
            (None, None) => return Err("輪廓沒標樓層，要給 floors".to_string()),
        };
        if floors == 0 {
            return Err("樓層數要大於 0".to_string());
        }
        let rect = self.footprint(&footprint.name);
        // 寫成「不是夠大」：整個被路蓋住時寬或深是負的，也要落在報錯那一邊
        if !(rect.width() >= MIN_BUILDING_SIDE && rect.height() >= MIN_BUILDING_SIDE) {
            return Err(format!(
                "裁掉壓到路的部分後只剩 {:.1} × {:.1} m",
                rect.width(),
                rect.height()
            ));
        }
        if !self.pedestrian_area().contains(rect.min) || !self.pedestrian_area().contains(rect.max)
        {
            return Err("超出邊界".to_string());
        }
        #[allow(clippy::cast_precision_loss)]
        let height = floors as f32 * FLOOR_HEIGHT;
        let center = rect.center();
        Ok((
            rect,
            PlacedBuilding {
                name: spec.name.clone(),
                pos: Vec3::new(center.x, height / 2.0, center.y),
                size: Vec3::new(rect.width(), height, rect.height()),
                facing: spec
                    .facing
                    .unwrap_or_else(|| street_side(rect, &self.segments)),
                front_road: None,
            },
        ))
    }
}

/// 同名路段合併成路，順序依第一次出現
fn build_streets(segments: &[RoadSegmentSpec]) -> Vec<Street> {
    let mut streets: Vec<Street> = Vec::new();
    for seg in segments {
        if !streets.iter().any(|s| s.name == seg.street) {
            streets.push(Street {
                name: seg.street.clone(),
                axis: seg.axis,
                at: seg.at,
                width: seg.width,
            });
        }
    }
    streets
}
