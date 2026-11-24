//! 真實的西門町資料：讀得進來、數字和規劃一致、推算出來的東西沒擺錯

use bevy::prelude::*;

use super::*;
use crate::world::constants::{PAVING_LIFT, ROAD_Y};

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn close_rect(rect: Rect, min_x: f32, min_z: f32, max_x: f32, max_z: f32) -> bool {
    close(rect.min.x, min_x)
        && close(rect.min.y, min_z)
        && close(rect.max.x, max_x)
        && close(rect.max.y, max_z)
}

/// 點落在哪些路段的路面上
fn segments_at(layout: &MapLayout, point: Vec2) -> Vec<&RoadSegmentSpec> {
    layout
        .segments
        .iter()
        .filter(|seg| segment_rect(seg).contains(point))
        .collect()
}

#[test]
fn ximending_loads_with_the_planned_street_grid() {
    let layout = ximending_layout();
    let b = &layout.bounds;
    assert_eq!(
        (b.min_x, b.max_x, b.min_z, b.max_z),
        (-321.5, 169.1, -178.9, 134.6)
    );
    assert_eq!(layout.segments.len(), 15);
    let names: Vec<&str> = layout.streets().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "康定路",
            "昆明街",
            "西寧南路",
            "漢中街",
            "中華路",
            "漢口街",
            "武昌街",
            "峨嵋街",
            "成都路"
        ]
    );
    assert_eq!(layout.signals.len(), 14);
    assert_eq!(layout.routes.len(), 5);
    assert_eq!(layout.buildings.len(), 8);
}

#[test]
fn road_segments_end_exactly_on_the_curb_of_the_street_they_meet() {
    // 武昌街徒步段：康定路東緣（−289.7 + 7.75）到中華路西緣（102.8 − 39.25）；
    // 東段從中華路東緣起。端點和路緣差 0.05 m 的話，遊戲會判成兩條路沒接上
    let layout = ximending_layout();
    let wuchang: Vec<(f32, f32)> = layout
        .segments
        .iter()
        .filter(|seg| seg.street == "武昌街")
        .map(|seg| (seg.from, seg.to))
        .collect();
    assert_eq!(
        wuchang,
        [(-321.5, -297.45), (-281.95, 63.55), (142.05, 169.1)]
    );
}

#[test]
fn every_signal_junction_is_a_full_crossroads_with_four_zebra_crossings() {
    // 14 個號誌路口四邊都有路（武昌街、漢中街、西寧南路分段的地方，兩段都接到路緣）
    let layout = ximending_layout();
    assert!(layout
        .signals
        .iter()
        .all(|junction| junction.arms == [true; 4]));
    let crossings = zebra_crossing_placements(&layout, 0.06);
    assert_eq!(crossings.len(), 14 * 4);
    assert!(crossings.iter().all(|(center, _, _)| center.y == 0.06));
    // 中華路×武昌街東側那一條：在中華路東緣（X 142.05）外 2.5 m，沿 Z 橫跨武昌街（寬 13）
    assert!(
        crossings.iter().any(|(center, length, is_east_west)| {
            center.distance(Vec3::new(144.55, 0.06, -82.2)) < 1e-3
                && close(*length, 13.0)
                && !is_east_west
        }),
        "{crossings:?}"
    );
}

#[test]
fn kunming_street_runs_north_south() {
    // 昆明街是南北向，在康定路和西寧南路之間
    let layout = ximending_layout();
    let kunming = layout.street("昆明街");
    assert_eq!(kunming.axis, RoadAxis::NorthSouth);
    assert!(layout.at("康定路") < kunming.at && kunming.at < layout.at("西寧南路"));
}

#[test]
fn spawn_is_on_the_pedestrian_crossing_of_hanzhong_and_emei() {
    let layout = ximending_layout();
    assert_eq!(layout.spawn, Vec2::new(5.0, -5.0));
    let here = segments_at(&layout, layout.spawn);
    assert!(
        !here.is_empty() && here.iter().all(|seg| seg.kind == RoadKind::Pedestrian),
        "{here:?}"
    );
}

#[test]
fn ground_walls_and_grid_follow_the_bounds() {
    let layout = ximending_layout();
    assert!(layout.ground_center.distance(Vec3::new(-76.2, 0.0, -22.15)) < 1e-3);
    assert!(
        layout
            .ground_collider_half_extents
            .distance(Vec3::new(345.3, 0.1, 256.75))
            < 1e-3
    );
    // 東牆在東邊界外 1 m
    assert!(close(layout.walls[0].center.x, 170.1));
    assert_eq!(layout.grid.origin, (-321.5, -178.9));
    assert_eq!((layout.grid.width, layout.grid.height), (246, 157));
}

#[test]
fn landmarks_are_cut_back_to_the_facade_lines() {
    let layout = ximending_layout();
    let rect = |name: &str| layout.building(name).rect();
    // 成品生活的輪廓伸進峨嵋街 3.4 m：北面退到峨嵋街南緣 Z 6.5
    assert!(close_rect(rect("成品生活"), -137.3, 6.5, -107.0, 26.7));
    // 獅子林伸進漢口街 0.1、西寧南路 1.2、武昌街 0.9 m：三面各退到路緣
    assert!(close_rect(rect("獅子林大樓"), -103.4, -139.9, -76.6, -88.7));
    // in87 影城伸進武昌街 1.6 m
    assert!(close_rect(rect("in87 影城"), -247.5, -110.7, -232.3, -88.7));
    // 峨嵋停車場伸進峨嵋街 1.8 m
    assert!(close_rect(rect("峨嵋停車場"), -138.9, -32.3, -94.6, -6.5));
    // 萬年大樓沒壓到路，照輪廓
    assert!(close_rect(rect("萬年大樓"), -100.1, 7.2, -76.8, 27.9));
}

#[test]
fn landmark_heights_follow_their_floors() {
    let layout = ximending_layout();
    let height = |name: &str| layout.building(name).size.y;
    assert_eq!(height("萬年大樓"), 35.0); // 10 層
    assert_eq!(height("西門紅樓"), 7.0); // 2 層
    assert_eq!(height("台北天后宮"), 7.0); // 自己給的 2 層
    assert_eq!(height("in87 影城"), 21.0); // 自己給的 6 層
}

#[test]
fn landmarks_face_their_streets() {
    let layout = ximending_layout();
    let facing = |name: &str| layout.building(name).facing;
    // 轉角的大樓朝比較寬的車行道
    assert_eq!(facing("萬年大樓"), Side::East); // 西寧南路
    assert_eq!(facing("獅子林大樓"), Side::East); // 西寧南路
    assert_eq!(facing("峨嵋停車場"), Side::South); // 峨嵋街
    assert_eq!(facing("成品生活"), Side::North); // 峨嵋街
    assert_eq!(facing("in87 影城"), Side::South); // 武昌街電影街
    assert_eq!(facing("西門町派出所"), Side::East); // 康定路
                                                    // 退縮在街廓裡的兩棟由資料指定
    assert_eq!(facing("西門紅樓"), Side::North);
    assert_eq!(facing("台北天后宮"), Side::South);
}

#[test]
fn the_east_loop_follows_the_one_way_streets() {
    // 漢口街往東 → 中華路往南 → 成都路往西 → 昆明街往北
    let layout = ximending_layout();
    let points = &layout.route("東環").points;
    let expected = [
        Vec3::new(-144.575, 0.0, -145.65),
        Vec3::new(85.175, 0.0, -145.65),
        Vec3::new(85.175, 0.0, 67.725),
        Vec3::new(-144.575, 0.0, 67.725),
    ];
    assert_eq!(points.len(), 4);
    for (point, want) in points.iter().zip(expected) {
        assert!(point.distance(want) < 1e-3, "{point} ≠ {want}");
    }
}

#[test]
fn npc_routes_stay_on_carriageways_and_turn_only_at_corners() {
    let layout = ximending_layout();
    for route in &layout.routes {
        let n = route.points.len();
        for (i, point) in route.points.iter().enumerate() {
            let here = segments_at(&layout, Vec2::new(point.x, point.z));
            assert!(
                here.iter().any(|seg| seg.kind == RoadKind::Asphalt),
                "{} 的第 {i} 點 {point} 不在車行道上",
                route.name
            );
            // 相鄰兩點只差一個軸：每一段都沿著一條路直走
            let next = route.points[(i + 1) % n];
            assert!(
                close(point.x, next.x) != close(point.z, next.z),
                "{} 的第 {i} 段 {point} → {next} 不是沿著一條路直走",
                route.name
            );
        }
    }
}

#[test]
fn lampposts_line_every_street_but_stay_out_of_junctions() {
    let layout = ximending_layout();
    let lampposts = lamppost_points(&layout);
    // 路網全長約 3.1 km、兩側各每 50 m 一盞，扣掉路口
    assert!(
        (90..=130).contains(&lampposts.len()),
        "{} 盞",
        lampposts.len()
    );
    for point in &lampposts {
        let here = segments_at(&layout, point.pos);
        assert_eq!(here.len(), 1, "{:?} 在路口裡或不在路上", point.pos);
        // 往路中間走 1 m 還在同一段路上（inward 沒指反）
        assert!(segment_rect(here[0]).contains(point.pos + point.inward));
    }
    for street in layout.streets() {
        assert!(
            lampposts
                .iter()
                .any(|p| segments_at(&layout, p.pos)[0].street == street.name),
            "{} 沒有路燈",
            street.name
        );
    }
}

/// 每一對交會的路：(名稱, 路口方塊——兩條路的路寬相交的那一塊, 北南西東哪幾側有路接進來)
fn junction_squares(layout: &MapLayout) -> Vec<(String, Rect, [bool; 4])> {
    let streets = layout.streets();
    let mut squares = Vec::new();
    for ns in streets.iter().filter(|s| s.axis == RoadAxis::NorthSouth) {
        for ew in streets.iter().filter(|s| s.axis == RoadAxis::EastWest) {
            if let Ok(junction) = layout.junction(&ns.name, &ew.name) {
                squares.push((
                    format!("{}×{}", ns.name, ew.name),
                    Rect::from_center_size(
                        Vec2::new(junction.center.x, junction.center.z),
                        Vec2::new(junction.ns_width, junction.ew_width),
                    ),
                    junction.arms,
                ));
            }
        }
    }
    squares
}

#[test]
fn nothing_stands_in_the_mouth_of_a_joining_street() {
    // 路燈、垃圾桶、販賣機不放在路口的方塊裡正對著接進來的路的那一側——包括橫向的路在路緣分段、
    // 路口那一塊不屬於它任何一段的路口（漢中街接峨嵋街的開口、峨嵋街徒步區接西寧南路的開口）。
    // 丁字路口沒有路接進來的那一側是連續的立面，可以放
    let layout = ximending_layout();
    let squares = junction_squares(&layout);
    assert_eq!(squares.len(), 19);
    let mut opposite_a_t_junction = 0;
    for (kind, points) in [
        ("路燈", lamppost_points(&layout)),
        ("垃圾桶", trash_can_points(&layout)),
        ("販賣機", vending_machine_points(&layout)),
    ] {
        for point in points {
            for (name, square, [north, south, west, east]) in &squares {
                if !square.contains(point.pos) {
                    continue;
                }
                // 點在哪條路的哪一側路緣，由它指向路中間的方向看得出來：
                // 指向 +Z 的在東西向路的北側路緣，正對的是南北向路往北的那一段，其餘類推
                let joined = if point.inward.y > 0.0 {
                    north
                } else if point.inward.y < 0.0 {
                    south
                } else if point.inward.x > 0.0 {
                    west
                } else {
                    east
                };
                assert!(!joined, "{kind} {:?} 在 {name} 的路口裡", point.pos);
                opposite_a_t_junction += 1;
            }
        }
    }
    // 至少有一個放在丁字路口的對面：峨嵋街南側、正對漢中街開口的垃圾桶
    assert!(opposite_a_t_junction >= 1);
}

#[test]
fn trash_cans_and_vending_machines_stand_only_on_pedestrian_streets() {
    let layout = ximending_layout();
    for (kind, points) in [
        ("垃圾桶", trash_can_points(&layout)),
        ("販賣機", vending_machine_points(&layout)),
    ] {
        assert!(
            (4..=30).contains(&points.len()),
            "{kind} {} 個",
            points.len()
        );
        for point in &points {
            let here = segments_at(&layout, point.pos);
            assert!(
                here.len() == 1 && here[0].kind == RoadKind::Pedestrian,
                "{kind} {:?}",
                point.pos
            );
        }
    }
}

#[test]
fn billboards_hang_side_by_side_on_the_cinema_front() {
    // in87 影城朝南（武昌街），南牆在 Z −88.7、中心 X −239.9；看板離牆 0.2 m、間距 5 m
    let placements = billboard_placements(&ximending_layout());
    let expected = [-244.9, -239.9, -234.9];
    assert_eq!(placements.len(), 3);
    let mut xs: Vec<f32> = placements.iter().map(|(pos, _)| pos.x).collect();
    xs.sort_by(f32::total_cmp);
    for ((pos, yaw), x) in placements.iter().zip(expected) {
        assert!(close(pos.z, -88.5) && close(pos.y, 8.0), "{pos}");
        assert_eq!(*yaw, 0.0);
        assert!(xs.iter().any(|have| close(*have, x)), "{xs:?}");
    }
}

#[test]
fn graffiti_wall_stands_inside_the_film_park() {
    let layout = ximending_layout();
    let park = layout.footprint("電影公園");
    // 公園的輪廓西邊伸進康定路 2.1 m，裁到康定路東緣
    assert!(close(park.min.x, -281.95), "{park:?}");
    let wall = graffiti_wall_position(&layout);
    assert!(close(wall.x, park.center().x) && close(wall.z, -72.2) && close(wall.y, 2.5));
    assert!(park.contains(Vec2::new(wall.x, wall.z)));
}

#[test]
fn neon_sign_hangs_just_outside_the_front_wall() {
    // 萬年大樓朝東：東牆在 X −76.8，招牌厚 0.3、背面離牆 0.1 → 中心在 X −76.55；高 35 m 的七成
    let (pos, yaw) = neon_sign_placement(&ximending_layout(), "萬年大樓", Vec3::new(6.0, 1.5, 0.3));
    assert!(pos.distance(Vec3::new(-76.55, 24.5, 17.55)) < 1e-3, "{pos}");
    assert!(close(yaw, std::f32::consts::FRAC_PI_2));
}

#[test]
fn shop_glass_sits_on_the_front_wall_near_a_corner() {
    let layout = ximending_layout();
    let glass = shop_glass_placements(&layout);
    assert_eq!(glass.len(), 4);
    // 萬年大樓朝東：玻璃離東牆 0.15 m，離北側牆角 4 m（Z 7.2 + 4）
    let (pos, yaw) = glass[0];
    assert!(pos.distance(Vec3::new(-76.65, 2.5, 11.2)) < 1e-3, "{pos}");
    assert!(close(yaw, std::f32::consts::FRAC_PI_2));
    // 每一片都在自己那棟的牆外、不在任何建築裡
    for (pos, _) in glass {
        let point = Vec2::new(pos.x, pos.z);
        assert!(
            layout.buildings.iter().all(|b| !b.rect().contains(point)),
            "{pos}"
        );
    }
}

#[test]
fn back_alley_points_are_behind_the_building() {
    let layout = ximending_layout();
    // 萬年大樓朝東，背面是西牆 X −100.1：牆外 1.5 m，沿牆方向（+Z）移 2 m
    let point = back_alley_point(&layout, "萬年大樓", 1.5, 2.0);
    assert!(
        point.distance(Vec3::new(-101.6, 0.0, 19.55)) < 1e-3,
        "{point}"
    );
}

#[test]
fn the_arrested_are_released_in_front_of_the_police_station() {
    // 派出所朝東（康定路）：東牆 X −305.8 外 3 m
    let pos = police_release_position(&ximending_layout());
    assert!(pos.distance(Vec3::new(-302.8, 0.0, -44.7)) < 1e-3, "{pos}");
}

#[test]
fn parked_vehicles_wait_on_the_pedestrian_streets_by_the_spawn() {
    let layout = ximending_layout();
    let scooter = parked_scooter_position(&layout);
    let car = parked_car_position(&layout);
    assert_eq!(scooter, Vec3::new(12.0, 0.0, -3.0));
    assert_eq!(car, Vec3::new(-3.0, 0.0, -15.0));
    for (pos, street) in [(scooter, "峨嵋街"), (car, "漢中街")] {
        let here = segments_at(&layout, Vec2::new(pos.x, pos.z));
        assert!(
            here.len() == 1 && here[0].street == street,
            "{pos}：{here:?}"
        );
    }
}

#[test]
fn puddles_lie_on_the_road_surface_they_are_on() {
    let layout = ximending_layout();
    let puddles = puddle_positions(&layout);
    assert!(puddles.len() > 50, "{} 灘", puddles.len());
    for pos in puddles {
        let here = segments_at(&layout, Vec2::new(pos.x, pos.z));
        assert_eq!(here.len(), 1, "{pos}");
        let surface = match here[0].kind {
            RoadKind::Asphalt => ROAD_Y,
            RoadKind::Pedestrian => ROAD_Y + PAVING_LIFT,
        };
        assert!(
            close(
                pos.y,
                surface + crate::world::PUDDLE_TOP - crate::world::PUDDLE_THICKNESS / 2.0
            ),
            "{pos}"
        );
        // 車行道的積水在車道上，不在兩側的人行道上；積水隨機放大、偏移後會伸到人行道底下，
        // 頂面要比人行道低才會被蓋住，也要比斑馬線高才蓋得過它
        if here[0].kind == RoadKind::Asphalt {
            let top = pos.y + crate::world::PUDDLE_THICKNESS / 2.0;
            assert!(
                top < ROAD_Y + crate::world::SIDEWALK_LIFT - 0.001
                    && top > ROAD_Y + crate::world::ZEBRA_TOP,
                "{pos} 的積水頂面在 {top}"
            );
            let across = match here[0].axis {
                RoadAxis::NorthSouth => pos.x,
                RoadAxis::EastWest => pos.z,
            };
            assert!(
                (across - here[0].at).abs() < here[0].width / 2.0 - SIDEWALK_WIDTH,
                "{pos} 在人行道上"
            );
        }
    }
}
