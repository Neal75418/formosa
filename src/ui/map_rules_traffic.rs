//! 新西門町的規則檢查（車與號誌）：生成出來的車停在哪裡、貼不貼地，號誌數量，
//! NPC 車開的地方有沒有東西擋著。共用的啟動流程與工具在 `map_rules`

use bevy::prelude::*;
use bevy_rapier3d::prelude::Collider;

use super::map_rules::{built_world, layout_of, on_a_road, positions_of, xz};
use crate::vehicle::{NpcVehicle, SignalHead, Vehicle, INITIAL_TRAFFIC};
use crate::world::SurfaceKind;

#[test]
fn vehicles_start_on_a_road() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let vehicles = positions_of::<Vehicle>(&mut app);
    // 出生點旁的機車、汽車，加上每條 NPC 路線一台
    assert_eq!(vehicles.len(), 2 + layout.routes.len());
    for pos in vehicles {
        assert!(on_a_road(&layout, xz(pos)), "{pos} 不在路面上");
    }
    // NPC 車生在車行道上，不在人行道、路緣石或分隔島上（出生點旁停著的兩台在徒步街）
    let surfaces = layout.road_surfaces();
    let npc_cars = positions_of::<NpcVehicle>(&mut app);
    assert_eq!(npc_cars.len(), layout.routes.len());
    for pos in npc_cars {
        let kinds: Vec<SurfaceKind> = surfaces
            .iter()
            .filter(|s| s.rect.contains(xz(pos)))
            .map(|s| s.kind)
            .collect();
        assert_eq!(kinds, [SurfaceKind::Carriageway], "NPC 車 {pos}");
    }
}

#[test]
fn every_npc_car_starts_in_its_lane_15_m_before_the_stop_line() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let world = app.world_mut();
    let cars: Vec<_> = world
        .query::<(&Transform, &Vehicle, &NpcVehicle)>()
        .iter(world)
        .map(|(transform, vehicle, npc)| (*transform, vehicle.vehicle_type, npc.clone()))
        .collect();
    assert_eq!(cars.len(), INITIAL_TRAFFIC.len());
    for (name, vehicle_type, _) in INITIAL_TRAFFIC {
        let (transform, spawned_type, npc) = cars
            .iter()
            .find(|(.., npc)| npc.route.is_some_and(|i| layout.routes[i].name == name))
            .unwrap_or_else(|| panic!("{name} 沒有車"));
        assert_eq!(*spawned_type, vehicle_type, "{name} 的車種");
        let start = layout.route(name).start;
        assert_eq!(npc.track, crate::vehicle::Track::Strip(start), "{name}");
        let strip = &layout.lanes.strips[start];
        let (along, lateral) = strip.path.project(xz(transform.translation));
        let stop = strip.stops.last().expect("開到有號誌的路口").at;
        assert!(
            (stop - along - 15.0).abs() < 0.01 && lateral.abs() < 0.01,
            "{name} 的車在停止線前 {} m、偏 {lateral} m",
            stop - along
        );
        let forward = xz(transform.forward().as_vec3());
        assert!(
            forward.dot(strip.heading.outward()) > 0.999,
            "{name} 的車頭朝 {forward}"
        );
    }
}

#[test]
fn nothing_solid_but_cars_and_people_stands_where_npc_cars_drive() {
    use crate::world::{collider_footprint, LanePath, ROAD_Y};
    use bevy_rapier3d::prelude::KinematicCharacterController;
    // NPC 車不看建築、街道家具、邊界牆：每一條車道段與連接線，公車的車身寬度（2.8 m）裡都沒有它們。
    // 離地 2 m 以上的不算，車從底下過。邊界牆就在路的盡頭，離邊界 4 m（公車長度的一半）內的不看
    let mut app = built_world();
    let layout = layout_of(&app);
    let world = app.world_mut();
    let mut colliders = world.query_filtered::<(
        &GlobalTransform,
        &Collider,
        Option<&Name>,
    ), (Without<Vehicle>, Without<KinematicCharacterController>)>();
    let mut grounds = 0;
    let mut solid: Vec<(Rect, String)> = Vec::new();
    for (global, collider, name) in colliders.iter(world) {
        let at = global.translation();
        if at.distance(layout.ground_center) < 1e-4 {
            grounds += 1;
            continue;
        }
        let bottom = at.y + collider.raw.compute_local_aabb().mins.y;
        if bottom < ROAD_Y + 2.0 {
            solid.push((
                collider_footprint(collider, global),
                format!("{name:?} {at:.1}"),
            ));
        }
    }
    assert_eq!(grounds, 1, "地面");
    assert!(solid.len() > 100, "只看到 {} 個碰撞體", solid.len());
    let lanes = &layout.lanes;
    let strips = lanes.strips.iter().map(|s| &s.path);
    let paths: Vec<&LanePath> = strips.chain(lanes.links.iter().map(|l| &l.path)).collect();
    let b = &layout.bounds;
    let inside = Rect::new(b.min_x, b.min_z, b.max_x, b.max_z).inflate(-4.0);
    let mut wrong = std::collections::BTreeSet::new();
    for path in paths {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let steps = (path.length() / 0.5).ceil() as u16;
        for k in 0..=steps {
            let p = path.at((f32::from(k) * 0.5).min(path.length())).pos;
            if !inside.contains(p) {
                continue;
            }
            for (rect, what) in &solid {
                if p.distance_squared(p.clamp(rect.min, rect.max)) < 1.4 * 1.4 {
                    wrong.insert(what.clone());
                }
            }
        }
    }
    assert!(wrong.is_empty(), "車道上有東西：{wrong:#?}");
}

#[test]
fn npc_cars_see_the_player_and_every_parked_car() {
    use crate::player::Player;
    let mut app = built_world();
    let seen = crate::vehicle::seen_by_npc_cars(app.world_mut());
    let world = app.world_mut();
    let expected: Vec<Entity> = world
        .query_filtered::<Entity, Or<(With<Player>, With<Vehicle>)>>()
        .iter(world)
        .collect();
    // 玩家、出生點旁的兩台、每條路線一台
    assert_eq!(expected.len(), 3 + INITIAL_TRAFFIC.len());
    for entity in expected {
        assert!(seen.contains(&entity), "{:?}", world.get::<Name>(entity));
    }
}

#[test]
fn one_signal_head_per_approach() {
    // 每個號誌點每一個有車開進來的方向一支：路口 35、兩種行人穿越各 2
    let mut app = built_world();
    let layout = layout_of(&app);
    let approaches: usize = layout
        .signal_sites()
        .iter()
        .map(|site| site.approaches.len())
        .sum();
    assert_eq!(approaches, 39);
    assert_eq!(positions_of::<SignalHead>(&mut app).len(), approaches);
}

/// root 與它底下所有 mesh 的頂點裡，世界座標最低的高度
fn lowest_visible_point(world: &World, root: Entity) -> f32 {
    let meshes = world.resource::<Assets<Mesh>>();
    let mut lowest = f32::INFINITY;
    let mut stack = vec![root];
    while let Some(entity) = stack.pop() {
        if let Some(children) = world.get::<Children>(entity) {
            stack.extend(children.iter());
        }
        let (Some(mesh), Some(global)) = (
            world.get::<Mesh3d>(entity),
            world.get::<GlobalTransform>(entity),
        ) else {
            continue;
        };
        let Some(positions) = meshes
            .get(&mesh.0)
            .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
            .and_then(bevy::mesh::VertexAttributeValues::as_float3)
        else {
            continue;
        };
        for p in positions {
            lowest = lowest.min(global.transform_point(Vec3::from(*p)).y);
        }
    }
    lowest
}

#[test]
fn vehicles_sit_on_the_ground_wheels_and_collider() {
    // 每台車看得到的最低點（輪底）要貼著物理地面的頂面，不陷進去也不浮著（±3 cm）。
    // 碰撞體的底也要在同一個高度：玩家上車後車子改由物理接手，會落在碰撞體的底上
    let mut app = built_world();
    let layout = layout_of(&app);
    let top = layout.ground_center.y + layout.ground_collider_half_extents.y;
    let world = app.world_mut();
    let vehicles: Vec<(Entity, String, f32)> = world
        .query::<(Entity, &Vehicle, &GlobalTransform, &Collider)>()
        .iter(world)
        .map(|(entity, vehicle, global, collider)| {
            let half = collider.as_cuboid().expect("要是方塊").half_extents();
            (
                entity,
                format!("{:?}", vehicle.vehicle_type),
                global.translation().y - half.y,
            )
        })
        .collect();
    assert!(
        vehicles.len() > INITIAL_TRAFFIC.len(),
        "{} 台",
        vehicles.len()
    );
    let mut wrong: Vec<String> = Vec::new();
    for (entity, kind, collider_bottom) in vehicles {
        let lowest = lowest_visible_point(world, entity);
        if (collider_bottom - top).abs() > 0.03 || (lowest - top).abs() > 0.03 {
            let line = format!("{kind}：最低點 {lowest:.2}、碰撞體底 {collider_bottom:.2}");
            if !wrong.contains(&line) {
                wrong.push(line);
            }
        }
    }
    wrong.sort();
    assert_eq!(wrong, Vec::<String>::new(), "物理地面的頂面在 {top}");
}

#[test]
fn zebra_stripes_are_built_where_the_layout_puts_them_on_two_shared_meshes() {
    use crate::world::{MARKING_THICKNESS, ROAD_Y, ZEBRA_TOP};
    use std::collections::{HashMap, HashSet};
    // 每條條紋一片：水平範圍取到 mm；頂面在柏油上 ZEBRA_TOP。南北向、東西向的路各共用一個 mesh
    #[allow(clippy::cast_possible_truncation)]
    let key = |rect: Rect| {
        let mm = |v: f32| (f64::from(v) * 1000.0).round() as i64;
        (
            mm(rect.min.x),
            mm(rect.min.y),
            mm(rect.max.x),
            mm(rect.max.y),
        )
    };
    let mut app = built_world();
    let layout = layout_of(&app);
    let mut expected: HashMap<_, usize> = HashMap::new();
    for zebra in layout.signal_sites().iter().flat_map(|s| &s.zebras) {
        for stripe in zebra.stripes() {
            *expected.entry(key(stripe)).or_default() += 1;
        }
    }
    assert!(expected.len() > 500, "只有 {} 條條紋", expected.len());
    let world = app.world_mut();
    let mut query = world.query::<(&Mesh3d, &GlobalTransform)>();
    let meshes = world.resource::<Assets<Mesh>>();
    let mut built: HashMap<_, usize> = HashMap::new();
    let mut handles = HashSet::new();
    for (mesh, transform) in query.iter(world) {
        let Some(positions) = meshes
            .get(&mesh.0)
            .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
            .and_then(bevy::mesh::VertexAttributeValues::as_float3)
        else {
            continue;
        };
        let (mut min, mut max) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for p in positions {
            min = min.min(Vec3::from(*p));
            max = max.max(Vec3::from(*p));
        }
        let at = transform.translation();
        // 條紋：MARKING_THICKNESS 厚、頂面在 ZEBRA_TOP 的薄片
        if (max.y - min.y - MARKING_THICKNESS).abs() > 1e-4
            || (at.y + max.y - (ROAD_Y + ZEBRA_TOP)).abs() > 1e-4
        {
            continue;
        }
        let rect = Rect::new(at.x + min.x, at.z + min.z, at.x + max.x, at.z + max.z);
        *built.entry(key(rect)).or_default() += 1;
        handles.insert(mesh.0.id());
    }
    assert_eq!(built, expected, "生成的條紋和佈局不一樣");
    assert_eq!(handles.len(), 2, "條紋用了 {} 個 mesh", handles.len());
}
